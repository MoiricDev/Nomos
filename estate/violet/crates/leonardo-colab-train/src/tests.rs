//! Fast CPU unit tests for `leonardo-colab-train`:
//! dynamic `0.5B` & `1.5B` Qwen2 config loading, LoRA merge algebraic exactness,
//! finite-difference LoRA gradient check, and multi-shard safetensors merge roundtrip.

use std::collections::HashMap;
use std::fs;

use candle_core::{DType, Device, Tensor};
use half::bf16;
use safetensors::{Dtype as StDtype, SafeTensors, serialize_to_file, tensor::TensorView};

use crate::data::{Rng64, margin_loss_and_weight};
use crate::lora::{LoraAdamW, LoraLinear};
use crate::qwen2::{LoraLoadSpec, Qwen2Config, Qwen2Model};

fn rand_tensor(shape: &[usize], bound: f32, rng: &mut Rng64, dev: &Device) -> Tensor {
    let n: usize = shape.iter().product();
    let v: Vec<f32> = (0..n).map(|_| rng.next_f32_uniform(bound)).collect();
    Tensor::from_vec(v, shape, dev).unwrap()
}

fn build_synthetic_tensors(cfg: &Qwen2Config, rng: &mut Rng64, dev: &Device) -> HashMap<String, Tensor> {
    let h = cfg.hidden_size;
    let inter = cfg.intermediate_size;
    let kv = cfg.num_key_value_heads * cfg.head_dim();
    let mut t = HashMap::new();
    t.insert("model.embed_tokens.weight".into(), rand_tensor(&[cfg.vocab_size, h], 0.2, rng, dev));
    t.insert("model.norm.weight".into(), Tensor::ones(h, DType::F32, dev).unwrap());
    for i in 0..cfg.num_hidden_layers {
        let p = format!("model.layers.{i}");
        t.insert(format!("{p}.input_layernorm.weight"), Tensor::ones(h, DType::F32, dev).unwrap());
        t.insert(format!("{p}.post_attention_layernorm.weight"), Tensor::ones(h, DType::F32, dev).unwrap());
        t.insert(format!("{p}.self_attn.q_proj.weight"), rand_tensor(&[h, h], 0.15, rng, dev));
        t.insert(format!("{p}.self_attn.q_proj.bias"), rand_tensor(&[h], 0.05, rng, dev));
        t.insert(format!("{p}.self_attn.k_proj.weight"), rand_tensor(&[kv, h], 0.15, rng, dev));
        t.insert(format!("{p}.self_attn.k_proj.bias"), rand_tensor(&[kv], 0.05, rng, dev));
        t.insert(format!("{p}.self_attn.v_proj.weight"), rand_tensor(&[kv, h], 0.15, rng, dev));
        t.insert(format!("{p}.self_attn.v_proj.bias"), rand_tensor(&[kv], 0.05, rng, dev));
        t.insert(format!("{p}.self_attn.o_proj.weight"), rand_tensor(&[h, h], 0.15, rng, dev));
        t.insert(format!("{p}.mlp.gate_proj.weight"), rand_tensor(&[inter, h], 0.15, rng, dev));
        t.insert(format!("{p}.mlp.up_proj.weight"), rand_tensor(&[inter, h], 0.15, rng, dev));
        t.insert(format!("{p}.mlp.down_proj.weight"), rand_tensor(&[h, inter], 0.15, rng, dev));
    }
    t
}

#[test]
fn dynamic_config_supports_05b_and_15b_shapes_and_full_depth_lora() {
    let mut rng = Rng64::new(11);
    // Scaled 0.5B-ratio config (14:2 GQA -> 7:1) and 1.5B-ratio config (12:2 GQA -> 6:1)
    for (layers, heads, kv_heads, hidden, inter) in [(3, 7, 1, 28, 56), (4, 6, 1, 24, 48)] {
        let cfg = Qwen2Config {
            vocab_size: 40,
            hidden_size: hidden,
            intermediate_size: inter,
            num_hidden_layers: layers,
            num_attention_heads: heads,
            num_key_value_heads: kv_heads,
            rms_norm_eps: 1e-6,
            rope_theta: 1_000_000.0,
            tie_word_embeddings: true,
        };
        let tensors = build_synthetic_tensors(&cfg, &mut rng, &Device::Cpu);
        let spec = LoraLoadSpec {
            lora_start_layer: 0,
            lora_r: 4,
            lora_alpha: 8.0,
            max_seq: 32,
            dtype: DType::F32,
        };
        let model = Qwen2Model::from_tensors(cfg, tensors, spec, &Device::Cpu, &mut rng).unwrap();
        assert_eq!(model.trainable_vars().len(), layers * 7 * 2);
        let lp = model.sequence_mean_logprob(&[1, 3, 5, 7, 9], 2).unwrap();
        let val = lp.to_scalar::<f32>().unwrap();
        assert!(val.is_finite() && val < 0.0);
    }
}

#[test]
fn lora_merge_is_algebraically_exact() {
    let dev = Device::Cpu;
    let mut rng = Rng64::new(7);
    let w = rand_tensor(&[12, 8], 0.3, &mut rng, &dev);
    let b = rand_tensor(&[12], 0.1, &mut rng, &dev);
    let layer = LoraLinear::new(w, Some(b.clone()), true, 4, 8.0, &mut rng).unwrap();
    layer
        .lora
        .as_ref()
        .unwrap()
        .b
        .set(&rand_tensor(&[12, 4], 0.25, &mut rng, &dev))
        .unwrap();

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
fn full_depth_finite_difference_lora_gradient_matches() {
    let mut rng = Rng64::new(123);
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
    let t = build_synthetic_tensors(&cfg, &mut rng, &Device::Cpu);
    let spec = LoraLoadSpec {
        lora_start_layer: 0,
        lora_r: 4,
        lora_alpha: 8.0,
        max_seq: 32,
        dtype: DType::F32,
    };
    let model = Qwen2Model::from_tensors(cfg, t, spec, &Device::Cpu, &mut rng).unwrap();
    let vars = model.trainable_vars();
    assert_eq!(vars.len(), 28);
    for (idx, v) in vars.iter().enumerate() {
        if idx % 2 == 1 {
            let shape = v.dims();
            v.set(&rand_tensor(shape, 0.15, &mut rng, &Device::Cpu)).unwrap();
        }
    }

    let pos_ids = [1u32, 4, 7, 12, 19, 25];
    let neg_ids = [1u32, 4, 7, 15, 22, 31];
    let resp_start = 3usize;
    let (cw, beta, gamma) = (0.25f64, 2.0f64, 0.35f64);
    let eval_loss = || -> f64 {
        let sp = model.sequence_mean_logprob(&pos_ids, resp_start).unwrap().to_scalar::<f32>().unwrap() as f64;
        let sn = model.sequence_mean_logprob(&neg_ids, resp_start).unwrap().to_scalar::<f32>().unwrap() as f64;
        let (ml, _) = margin_loss_and_weight(sp, sn, beta, gamma);
        -sp + cw * ml
    };

    let (sp, gp) = model.sequence_mean_logprob_and_grads(&pos_ids, resp_start, 2).unwrap();
    let (sn, gn) = model.sequence_mean_logprob_and_grads(&neg_ids, resp_start, 2).unwrap();
    let (_, p_err) = margin_loss_and_weight(sp, sn, beta, gamma);
    let (w_pos, w_neg) = (-(1.0 + cw * beta * p_err), cw * beta * p_err);

    let eps = 2e-3f32;
    for &v_idx in &[0usize, 1usize, 14usize, 27usize] {
        let var = &vars[v_idx];
        let g_ana = ((gp.get(var).unwrap() * w_pos).unwrap() + (gn.get(var).unwrap() * w_neg).unwrap())
            .unwrap()
            .flatten_all()
            .unwrap()
            .to_vec1::<f32>()
            .unwrap();
        let orig = var.as_tensor().flatten_all().unwrap().to_vec1::<f32>().unwrap();
        let shape = var.dims().to_vec();
        let (best_k, &ana_val) = g_ana
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
            .unwrap();
        assert!(ana_val.abs() > 1e-5);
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
        assert!(rel_err < 2e-2, "var {v_idx}[{best_k}] ana={ana_val:.6} fd={fd:.6} rel={rel_err:.4}");
    }

    let before = eval_loss();
    let mut opt = LoraAdamW::new(vars, 0.01, 1.0).unwrap();
    opt.accumulate(&gp, w_pos).unwrap();
    opt.accumulate(&gn, w_neg).unwrap();
    opt.step(1e-2).unwrap();
    assert!(eval_loss() < before);
}

#[test]
fn multi_shard_load_and_bf16_merge_roundtrip() {
    let tmp = std::env::temp_dir().join(format!("x39-shard-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();
    let cfg = Qwen2Config {
        vocab_size: 32,
        hidden_size: 16,
        intermediate_size: 32,
        num_hidden_layers: 2,
        num_attention_heads: 4,
        num_key_value_heads: 2,
        rms_norm_eps: 1e-6,
        rope_theta: 10_000.0,
        tie_word_embeddings: true,
    };
    let cfg_path = tmp.join("config.json");
    fs::write(&cfg_path, serde_json::to_string(&cfg).unwrap()).unwrap();
    let mut rng = Rng64::new(99);
    let tensors = build_synthetic_tensors(&cfg, &mut rng, &Device::Cpu);

    // Split across 2 shards (layer 0 + globals in shard 1, layer 1 in shard 2).
    let (mut s1, mut s2) = (Vec::new(), Vec::new());
    for (name, t) in tensors {
        let shape = t.dims().to_vec();
        let vals = t.to_dtype(DType::BF16).unwrap().flatten_all().unwrap().to_vec1::<bf16>().unwrap();
        let mut bytes = Vec::with_capacity(vals.len() * 2);
        for v in vals {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        if name.starts_with("model.layers.1.") {
            s2.push((name, shape, bytes));
        } else {
            s1.push((name, shape, bytes));
        }
    }
    let write_shard = |items: &[(String, Vec<usize>, Vec<u8>)], p: &std::path::Path| {
        let views: Vec<(String, TensorView<'_>)> = items
            .iter()
            .map(|(n, sh, b)| (n.clone(), TensorView::new(StDtype::BF16, sh.clone(), b).unwrap()))
            .collect();
        serialize_to_file(views, None, p).unwrap();
    };
    let p1 = tmp.join("model-00001-of-00002.safetensors");
    let p2 = tmp.join("model-00002-of-00002.safetensors");
    write_shard(&s1, &p1);
    write_shard(&s2, &p2);

    let spec = LoraLoadSpec { lora_start_layer: 0, lora_r: 4, lora_alpha: 8.0, max_seq: 32, dtype: DType::F32 };
    let model = Qwen2Model::load_safetensors_shards(&cfg_path, &[p1.clone(), p2.clone()], spec, &Device::Cpu, &mut rng).unwrap();
    let out_st = tmp.join("merged.safetensors");
    let (count, bytes, sha, merged_lin) = model.save_merged_safetensors(&[p1, p2], &out_st).unwrap();
    assert_eq!(count, s1.len() + s2.len());
    assert_eq!(merged_lin, 14);
    assert!(bytes > 0 && sha.len() == 64);
    let raw = fs::read(&out_st).unwrap();
    let st = SafeTensors::deserialize(&raw).unwrap();
    assert_eq!(st.names().len(), count);
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn kv_cache_matches_full_forward_logits_and_exact_quotient_reward() {
    let mut rng = Rng64::new(0x00BE_EF43);
    let cfg = Qwen2Config {
        vocab_size: 48, hidden_size: 16, intermediate_size: 32, num_hidden_layers: 2,
        num_attention_heads: 4, num_key_value_heads: 2, rms_norm_eps: 1e-6, rope_theta: 10000.0,
        tie_word_embeddings: true,
    };
    let tensors = build_synthetic_tensors(&cfg, &mut rng, &Device::Cpu);
    let spec = LoraLoadSpec { lora_start_layer: 0, lora_r: 4, lora_alpha: 8.0, max_seq: 32, dtype: DType::F32 };
    let model = Qwen2Model::from_tensors(cfg, tensors, spec, &Device::Cpu, &mut rng).unwrap();

    let prompt = [1u32, 7, 13, 4];
    let cont = [9u32, 2, 15];
    let full: Vec<u32> = prompt.iter().chain(&cont).copied().collect();
    let h = model.forward_hidden(&full).unwrap();
    let last_h = h.narrow(1, full.len() - 1, 1).unwrap().reshape((1, 16)).unwrap();
    let ref_logits = last_h.matmul(&model.lm_head_t).unwrap().flatten_all().unwrap().to_vec1::<f32>().unwrap();
    let cached_logits = model.eval_next_token_logits_cached(&prompt, &cont).unwrap();
    let max_diff = ref_logits.iter().zip(&cached_logits).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
    assert!(max_diff < 1e-4, "KV cache logit drift: {max_diff}");

    use crate::reward::{RolloutDisposition, score_rollout};
    // Astra 3-wire role_level equivalence: (x==0 || x==1) <=> (x<=1)
    let gold = r#"{"status":"ground","precondition":[],"rule_dnf":[[{"var":"role_level","op":"<=","val":1}]]}"#;
    let eq_c = r#"{"status":"ground","precondition":[],"rule_dnf":[[{"var":"role_level","op":"==","val":0}],[{"var":"role_level","op":"==","val":1}]]}"#;
    let vac = r#"{"status":"ground","precondition":[{"var":"role_level","op":"<=","val":1}],"rule_dnf":[[{"var":"role_level","op":"<=","val":1}]]}"#;
    let abst = r#"{"status":"abstain_ambiguous","precondition":[],"rule_dnf":[]}"#;
    let noncanon = r#"{"status":"abstain_ambiguous","precondition":[{"var":"mfa","op":"==","val":1}],"rule_dnf":[]}"#;

    assert_eq!(score_rollout(gold, eq_c).disposition, RolloutDisposition::ExactMatch);
    assert_eq!(score_rollout(gold, vac).disposition, RolloutDisposition::InvalidOrVacuous);
    assert_eq!(score_rollout(gold, abst).disposition, RolloutDisposition::AbstentionOnGroundable);
    assert_eq!(score_rollout(gold, "{broken").disposition, RolloutDisposition::MalformedJson);
    assert_eq!(score_rollout(abst, abst).disposition, RolloutDisposition::ExactMatch);
    assert_eq!(score_rollout(abst, noncanon).disposition, RolloutDisposition::NonCanonicalAbstention);
}
