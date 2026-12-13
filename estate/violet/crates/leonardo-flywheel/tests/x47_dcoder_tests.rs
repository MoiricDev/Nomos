//! Unit tests for `OpenDcoderDiffusion` bidirectional attention, right-shifted logits,
//! schedule convergence, and balanced JSON extraction.
#![forbid(unsafe_code)]

use std::collections::HashMap;

use candle_core::{DType, Device, Tensor};
use leonardo_flywheel::eval_ladder_dcoder::{
    DEFAULT_DCODER_EPS, DEFAULT_DCODER_STEPS, compute_num_to_unmask,
    extract_dcoder_json_or_trimmed, right_shift_logits_2d, trim_special_padding,
};
use leonardo_flywheel::qwen2::{LoraLoadSpec, Qwen2Config, Qwen2Model};
use leonardo_flywheel::qwen2_merge::attention_mask_f32;
use leonardo_flywheel::sys_metrics::Rng64;

fn rand_tensor(shape: &[usize], bound: f32, rng: &mut Rng64, dev: &Device) -> Tensor {
    let n: usize = shape.iter().product();
    let v: Vec<f32> = (0..n).map(|_| rng.next_f32_uniform(bound)).collect();
    Tensor::from_vec(v, shape, dev).unwrap()
}

fn tiny_bidir_qwen2(rng: &mut Rng64) -> Qwen2Model {
    let dev = Device::Cpu;
    let cfg = Qwen2Config {
        vocab_size: 48,
        hidden_size: 16,
        intermediate_size: 32,
        num_hidden_layers: 2,
        num_attention_heads: 4,
        num_key_value_heads: 2,
        rms_norm_eps: 1e-6,
        rope_theta: 10_000.0,
        tie_word_embeddings: true,
    };
    let (h, inter, kv) = (
        cfg.hidden_size,
        cfg.intermediate_size,
        cfg.num_key_value_heads * cfg.head_dim(),
    );
    let mut t = HashMap::new();
    t.insert(
        "model.embed_tokens.weight".into(),
        rand_tensor(&[cfg.vocab_size, h], 0.2, rng, &dev),
    );
    t.insert(
        "model.norm.weight".into(),
        Tensor::ones(h, DType::F32, &dev).unwrap(),
    );
    for i in 0..cfg.num_hidden_layers {
        let p = format!("model.layers.{i}");
        t.insert(
            format!("{p}.input_layernorm.weight"),
            Tensor::ones(h, DType::F32, &dev).unwrap(),
        );
        t.insert(
            format!("{p}.post_attention_layernorm.weight"),
            Tensor::ones(h, DType::F32, &dev).unwrap(),
        );
        t.insert(
            format!("{p}.self_attn.q_proj.weight"),
            rand_tensor(&[h, h], 0.15, rng, &dev),
        );
        t.insert(
            format!("{p}.self_attn.q_proj.bias"),
            rand_tensor(&[h], 0.05, rng, &dev),
        );
        t.insert(
            format!("{p}.self_attn.k_proj.weight"),
            rand_tensor(&[kv, h], 0.15, rng, &dev),
        );
        t.insert(
            format!("{p}.self_attn.k_proj.bias"),
            rand_tensor(&[kv], 0.05, rng, &dev),
        );
        t.insert(
            format!("{p}.self_attn.v_proj.weight"),
            rand_tensor(&[kv, h], 0.15, rng, &dev),
        );
        t.insert(
            format!("{p}.self_attn.v_proj.bias"),
            rand_tensor(&[kv], 0.05, rng, &dev),
        );
        t.insert(
            format!("{p}.self_attn.o_proj.weight"),
            rand_tensor(&[h, h], 0.15, rng, &dev),
        );
        t.insert(
            format!("{p}.mlp.gate_proj.weight"),
            rand_tensor(&[inter, h], 0.15, rng, &dev),
        );
        t.insert(
            format!("{p}.mlp.up_proj.weight"),
            rand_tensor(&[inter, h], 0.15, rng, &dev),
        );
        t.insert(
            format!("{p}.mlp.down_proj.weight"),
            rand_tensor(&[h, inter], 0.15, rng, &dev),
        );
    }
    let spec = LoraLoadSpec {
        lora_start_layer: cfg.num_hidden_layers,
        lora_r: 0,
        lora_alpha: 1.0,
        max_seq: 32,
        dtype: DType::F32,
    };
    Qwen2Model::from_tensors(cfg, t, spec, &dev, rng).unwrap()
}

#[test]
fn causal_false_differs_from_causal_true_and_right_shift_matches() {
    let dev = Device::Cpu;
    let m_c = attention_mask_f32(4, true, &dev)
        .unwrap()
        .reshape((4, 4))
        .unwrap()
        .to_vec2::<f32>()
        .unwrap();
    let m_b = attention_mask_f32(4, false, &dev)
        .unwrap()
        .reshape((4, 4))
        .unwrap()
        .to_vec2::<f32>()
        .unwrap();
    assert_eq!(m_c[0][3], -1e9);
    assert_eq!(m_b[0][3], 0.0);

    let mut rng = Rng64::new(99);
    let model = tiny_bidir_qwen2(&mut rng);
    let ids_a = [3u32, 7, 11, 15];
    let ids_b = [3u32, 7, 11, 29];

    let hc_a = model.forward_hidden_mode(&ids_a, true).unwrap();
    let hc_b = model.forward_hidden_mode(&ids_b, true).unwrap();
    let c_diff = (&hc_a.narrow(1, 0, 3).unwrap() - &hc_b.narrow(1, 0, 3).unwrap())
        .unwrap()
        .abs()
        .unwrap()
        .max_all()
        .unwrap()
        .to_scalar::<f32>()
        .unwrap();
    assert!(c_diff < 1e-6, "causal prefix must ignore future token");

    let hb_a = model.forward_hidden_mode(&ids_a, false).unwrap();
    let hb_b = model.forward_hidden_mode(&ids_b, false).unwrap();
    let b_diff = (&hb_a.narrow(1, 0, 3).unwrap() - &hb_b.narrow(1, 0, 3).unwrap())
        .unwrap()
        .abs()
        .unwrap()
        .max_all()
        .unwrap()
        .to_scalar::<f32>()
        .unwrap();
    assert!(
        b_diff > 1e-4,
        "bidirectional prefix must depend on future token"
    );

    let h_2d = hb_a.reshape((4, model.cfg.hidden_size)).unwrap();
    let full_shifted = right_shift_logits_2d(&model.lm_head_logits(&h_2d).unwrap())
        .unwrap()
        .narrow(0, 2, 2)
        .unwrap();
    let fast_shifted = model
        .lm_head_logits(&h_2d.narrow(0, 1, 2).unwrap())
        .unwrap();
    let s_diff = (&full_shifted - &fast_shifted)
        .unwrap()
        .abs()
        .unwrap()
        .max_all()
        .unwrap()
        .to_scalar::<f32>()
        .unwrap();
    assert!(
        s_diff < 1e-6,
        "shifted slice must match right_shift_logits_2d"
    );
}

#[test]
fn dcoder_schedule_unmasks_all_and_extracts_balanced_json() {
    let logits =
        Tensor::from_vec(vec![1.0f32, 2.0, 3.0, 4.0, 5.0, 6.0], (3, 2), &Device::Cpu).unwrap();
    let shifted = right_shift_logits_2d(&logits)
        .unwrap()
        .to_vec2::<f32>()
        .unwrap();
    assert_eq!(
        shifted,
        vec![vec![1.0, 2.0], vec![1.0, 2.0], vec![3.0, 4.0]]
    );

    for gen_len in [1usize, 4, 17, 64, 384] {
        let mut rem = gen_len;
        for i in 0..DEFAULT_DCODER_STEPS {
            let t = 1.0 - (1.0 - DEFAULT_DCODER_EPS) * (i as f64) / (DEFAULT_DCODER_STEPS as f64);
            let s =
                1.0 - (1.0 - DEFAULT_DCODER_EPS) * ((i + 1) as f64) / (DEFAULT_DCODER_STEPS as f64);
            rem -= compute_num_to_unmask(rem, i, DEFAULT_DCODER_STEPS, t, s, DEFAULT_DCODER_EPS);
        }
        assert_eq!(rem, 0, "schedule left masked tokens for gen_len={gen_len}");
    }

    let fenced = "Answer:\n```json\n{\"s\":\"sat\",\"o\":\"&\",\"b\":[{\"j\":\"&\",\"a\":[\"mfa==1\"]}]}\n```\n";
    assert_eq!(
        extract_dcoder_json_or_trimmed(fenced, false),
        r#"{"s":"sat","o":"&","b":[{"j":"&","a":["mfa==1"]}]}"#
    );
    assert_eq!(
        trim_special_padding(&[151_643, 10, 20, 151_643, 30], 151_643),
        &[10, 20]
    );
}
