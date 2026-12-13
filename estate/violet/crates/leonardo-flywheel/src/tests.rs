//! Fast CPU unit tests for `leonardo-flywheel`:
//! tiny-config Qwen2 forward pass, LoRA merge algebraic exactness, finite-difference
//! LoRA gradient check (SFT + contrastive chain rule), and Qwen2 ChatML tokenizer check.

use std::collections::HashMap;
use std::path::Path;

use candle_core::{DType, Device, Tensor};
use tokenizers::Tokenizer;

use crate::lora::{LoraAdamW, LoraLinear};
use crate::qwen2::{LoraLoadSpec, Qwen2Config, Qwen2Model};
use crate::sys_metrics::Rng64;
use crate::train::{BASE_MODEL_DIR, QWEN_EOS_TOKEN_ID, encode_chat_turn, margin_loss_and_weight};

fn rand_tensor(shape: &[usize], bound: f32, rng: &mut Rng64, dev: &Device) -> Tensor {
    let n: usize = shape.iter().product();
    let v: Vec<f32> = (0..n).map(|_| rng.next_f32_uniform(bound)).collect();
    Tensor::from_vec(v, shape, dev).unwrap()
}

fn tiny_qwen2(rng: &mut Rng64, lora_start: usize) -> Qwen2Model {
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
    let h = cfg.hidden_size;
    let inter = cfg.intermediate_size;
    let kv = cfg.num_key_value_heads * cfg.head_dim();
    let mut t = HashMap::new();
    t.insert("model.embed_tokens.weight".into(), rand_tensor(&[cfg.vocab_size, h], 0.2, rng, &dev));
    t.insert("model.norm.weight".into(), Tensor::ones(h, DType::F32, &dev).unwrap());
    for i in 0..cfg.num_hidden_layers {
        let p = format!("model.layers.{i}");
        t.insert(format!("{p}.input_layernorm.weight"), Tensor::ones(h, DType::F32, &dev).unwrap());
        t.insert(format!("{p}.post_attention_layernorm.weight"), Tensor::ones(h, DType::F32, &dev).unwrap());
        t.insert(format!("{p}.self_attn.q_proj.weight"), rand_tensor(&[h, h], 0.15, rng, &dev));
        t.insert(format!("{p}.self_attn.q_proj.bias"), rand_tensor(&[h], 0.05, rng, &dev));
        t.insert(format!("{p}.self_attn.k_proj.weight"), rand_tensor(&[kv, h], 0.15, rng, &dev));
        t.insert(format!("{p}.self_attn.k_proj.bias"), rand_tensor(&[kv], 0.05, rng, &dev));
        t.insert(format!("{p}.self_attn.v_proj.weight"), rand_tensor(&[kv, h], 0.15, rng, &dev));
        t.insert(format!("{p}.self_attn.v_proj.bias"), rand_tensor(&[kv], 0.05, rng, &dev));
        t.insert(format!("{p}.self_attn.o_proj.weight"), rand_tensor(&[h, h], 0.15, rng, &dev));
        t.insert(format!("{p}.mlp.gate_proj.weight"), rand_tensor(&[inter, h], 0.15, rng, &dev));
        t.insert(format!("{p}.mlp.up_proj.weight"), rand_tensor(&[inter, h], 0.15, rng, &dev));
        t.insert(format!("{p}.mlp.down_proj.weight"), rand_tensor(&[h, inter], 0.15, rng, &dev));
    }
    let spec = LoraLoadSpec {
        lora_start_layer: lora_start,
        lora_r: 4,
        lora_alpha: 8.0,
        max_seq: 32,
        dtype: DType::F32,
    };
    Qwen2Model::from_tensors(cfg, t, spec, &dev, rng).unwrap()
}

#[test]
fn lora_merge_is_algebraically_exact() {
    let dev = Device::Cpu;
    let mut rng = Rng64::new(7);
    let w = rand_tensor(&[12, 8], 0.3, &mut rng, &dev);
    let b = rand_tensor(&[12], 0.1, &mut rng, &dev);
    let layer = LoraLinear::new(w, Some(b.clone()), true, 4, 8.0, &mut rng).unwrap();
    // Set non-zero B so LoRA delta is non-trivial!
    let lora = layer.lora.as_ref().unwrap();
    lora.b.set(&rand_tensor(&[12, 4], 0.25, &mut rng, &dev)).unwrap();

    let x = rand_tensor(&[2, 5, 8], 0.5, &mut rng, &dev);
    let y_lora = layer.forward(&x).unwrap();
    let merged_w = layer.merged_weight().unwrap();
    let merged_layer = LoraLinear::new(merged_w, Some(b), false, 4, 8.0, &mut rng).unwrap();
    let y_merged = merged_layer.forward(&x).unwrap();

    let max_diff = (y_lora - y_merged)
        .unwrap()
        .abs()
        .unwrap()
        .flatten_all()
        .unwrap()
        .to_vec1::<f32>()
        .unwrap()
        .into_iter()
        .fold(0.0f32, f32::max);
    assert!(max_diff < 1e-5, "LoRA merge mismatch: {max_diff}");
}

#[test]
fn tiny_qwen2_forward_and_finite_difference_lora_gradient() {
    let mut rng = Rng64::new(123);
    let model = tiny_qwen2(&mut rng, 1);
    let vars = model.trainable_vars();
    // Layer 1 has 7 projections * 2 (A, B) = 14 trainable LoRA vars.
    assert_eq!(vars.len(), 14);

    // Perturb B matrices to non-zero so gradients on BOTH A and B are non-zero!
    for (idx, v) in vars.iter().enumerate() {
        if idx % 2 == 1 {
            let shape = v.dims();
            v.set(&rand_tensor(shape, 0.15, &mut rng, &Device::Cpu)).unwrap();
        }
    }

    let pos_ids = [1u32, 4, 7, 12, 19, 25];
    let neg_ids = [1u32, 4, 7, 15, 22, 31];
    let resp_start = 3usize;
    let (cw, beta, gamma) = (0.35f64, 2.0f64, 0.5f64);

    let eval_loss = || -> f64 {
        let sp = model.sequence_mean_logprob(&pos_ids, resp_start).unwrap().to_scalar::<f32>().unwrap() as f64;
        let sn = model.sequence_mean_logprob(&neg_ids, resp_start).unwrap().to_scalar::<f32>().unwrap() as f64;
        let (ml, _) = margin_loss_and_weight(sp, sn, beta, gamma);
        -sp + cw * ml
    };

    // Analytical chain-rule gradient using the chunked cross-entropy surrogate (chunk=2 on resp_len=3)
    let (sp, gp) = model.sequence_mean_logprob_and_grads(&pos_ids, resp_start, 2).unwrap();
    let (sn, gn) = model.sequence_mean_logprob_and_grads(&neg_ids, resp_start, 2).unwrap();
    let (_, p_err) = margin_loss_and_weight(sp, sn, beta, gamma);
    let w_pos = -(1.0 + cw * beta * p_err);
    let w_neg = cw * beta * p_err;

    // Check finite difference on both an A var (idx 0) and a B var (idx 1)
    let eps = 1e-3f32;
    for &v_idx in &[0usize, 1usize, 12usize, 13usize] {
        let var = &vars[v_idx];
        let g_ana = ((gp.get(var).unwrap() * w_pos).unwrap()
            + (gn.get(var).unwrap() * w_neg).unwrap())
            .unwrap()
            .flatten_all()
            .unwrap()
            .to_vec1::<f32>()
            .unwrap();
        let orig = var.as_tensor().flatten_all().unwrap().to_vec1::<f32>().unwrap();
        let shape = var.dims().to_vec();
        // Pick element with largest analytical gradient magnitude for clean FD check.
        let (best_k, &ana_val) = g_ana
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
            .unwrap();
        assert!(ana_val.abs() > 1e-5, "expected non-zero LoRA grad for var {v_idx}, got {ana_val}");

        let mut plus = orig.clone();
        plus[best_k] += eps;
        var.set(&Tensor::from_vec(plus, shape.as_slice(), &Device::Cpu).unwrap()).unwrap();
        let l_plus = eval_loss();

        let mut minus = orig.clone();
        minus[best_k] -= eps;
        var.set(&Tensor::from_vec(minus, shape.as_slice(), &Device::Cpu).unwrap()).unwrap();
        let l_minus = eval_loss();

        var.set(&Tensor::from_vec(orig, shape.as_slice(), &Device::Cpu).unwrap()).unwrap();
        let fd = (l_plus - l_minus) / (2.0 * eps as f64);
        let rel_err = (fd - ana_val as f64).abs() / fd.abs().max(1e-4);
        assert!(
            rel_err < 2e-2,
            "var {v_idx}[{best_k}] FD mismatch: ana={ana_val:.6} fd={fd:.6} rel={rel_err:.4}"
        );
    }

    // Verify AdamW step decreases loss on the training pair.
    let before = eval_loss();
    let mut opt = LoraAdamW::new(vars, 0.01, 1.0).unwrap();
    opt.accumulate(&gp, w_pos).unwrap();
    opt.accumulate(&gn, w_neg).unwrap();
    opt.step(1e-2).unwrap();
    let after = eval_loss();
    assert!(after < before, "AdamW step must decrease loss: before={before} after={after}");
}

#[test]
fn qwen2_chatml_tokenizer_encodes_special_tokens() {
    let tok_path = Path::new(BASE_MODEL_DIR).join("tokenizer.json");
    if !tok_path.is_file() {
        return;
    }
    let tok = Tokenizer::from_file(&tok_path).unwrap();
    let (ids, resp_start) = encode_chat_turn(
        &tok,
        &[("system", "S"), ("user", "U")],
        r#"{"status":"abstain_ambiguous","precondition":[],"rule_dnf":[]}"#,
    )
    .unwrap();
    assert_eq!(ids[0], 151_644, "first token must be <|im_start|>");
    assert_eq!(*ids.last().unwrap(), QWEN_EOS_TOKEN_ID, "last token must be <|im_end|>");
    assert!(resp_start > 6 && ids.len() > resp_start + 5);
}
