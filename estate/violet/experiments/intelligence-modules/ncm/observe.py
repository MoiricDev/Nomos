#!/usr/bin/env python3
"""Observe a representative NCM inference with read-only activation hooks."""

import argparse
from contextlib import ExitStack
import hashlib
import json
import os
from pathlib import Path
import resource
import sys
import time
from unittest.mock import patch

import torch
from torch.nn import functional as F

from predict import read_cases
from inference import Ncm


BUNDLES = {"xsum": "ncm-xsum", "tinystories": "ncm-tinystories", "sudoku": "ncm-sudoku-easy"}


def tensor_digest(tensor):
    raw = tensor.detach().contiguous().view(-1).view(torch.uint8).numpy()
    return hashlib.sha256(memoryview(raw)).hexdigest()


def describe(tensor, full_digest=False):
    flat = tensor.detach().reshape(-1)
    finite = torch.isfinite(flat)
    finite_count = int(finite.sum().item())
    all_finite = finite_count == flat.numel()
    return {
        "shape": list(tensor.shape),
        "dtype": str(tensor.dtype).removeprefix("torch."),
        "numel": flat.numel(),
        "finite": all_finite,
        "finite_count": finite_count,
        "l2_norm": float(torch.linalg.vector_norm(flat.float()).item()) if all_finite else None,
        "sample_elements": min(256, flat.numel()),
        "sample_sha256": tensor_digest(flat[:256]),
        **({"tensor_sha256": tensor_digest(flat)} if full_digest else {}),
    }


def tensors(values):
    return [describe(value) for value in values if isinstance(value, torch.Tensor)]


class Stage:
    def __init__(self, path, class_name, checkpoint_id=None, names=()):
        self.record = {"path": path, "class": class_name, "checkpoint_id": checkpoint_id,
                       "parameter_names": list(names), "calls": 0}

    def observe(self, args, outputs):
        self.record["calls"] += 1
        if self.record["calls"] == 1:
            self.record["first_call"] = {"input": tensors(args), "output": tensors(outputs)}


class Trace:
    def __init__(self, bundle, model):
        self.bundle = bundle
        self.ncm = model
        self.stages = []
        self.weights = {}
        self.level_sampling = []
        self.draws = []
        self.transitions = []
        self.decoder_levels = []
        self.greedy_ids = []
        self.hooks = ExitStack()

    def stage(self, path, class_name, checkpoint_id=None, names=()):
        stage = Stage(path, class_name, checkpoint_id, names)
        self.stages.append(stage.record)
        return stage

    def watch(self, owner, path, role, *, hash_weights=False):
        module = owner.get_submodule(path)
        checkpoint_id = f"{self.bundle}/{role}"
        parameters = dict(module.named_parameters())
        names = [f"{path}.{name}" for name in parameters]
        stage = self.stage(path, type(module).__name__, checkpoint_id, names)
        if hash_weights:
            for name, parameter in parameters.items():
                self.weight(checkpoint_id, f"{path}.{name}", parameter)

        def hook(_module, args, output):
            values = output if isinstance(output, tuple) else (output,)
            stage.observe(args, values)
            if path == "decoder.output_layer":
                self.greedy_ids[:] = output.argmax(-1).tolist()[0]

        handle = module.register_forward_hook(hook)
        self.hooks.callback(handle.remove)

    def weight(self, checkpoint_id, name, tensor, *, serialized_path=True):
        storage_key = f"model/{name}" if serialized_path else None
        self.weights[checkpoint_id, name] = {
            "checkpoint_id": checkpoint_id, "parameter_name": name,
            "serialized_path": storage_key, **describe(tensor, full_digest=True),
        }

    def watch_methods(self):
        net, vq = self.ncm.model, self.ncm.codec.vqvae.vq
        raw_sample = net._sample_level_raw
        transition = vq.get_next_autoregressive_input
        decode_levels = vq.idx_to_zhats
        multinomial = torch.multinomial
        sdpa = F.scaled_dot_product_attention
        attn_stage = self.stage("torch.nn.functional.scaled_dot_product_attention", "TorchOperator")
        sample_stage = self.stage("_sample_level_raw", "NextConceptTransformer", f"{self.bundle}/generator")
        residual_stage = self.stage("vq.get_next_autoregressive_input", type(vq).__name__, f"{self.bundle}/tokenizer")
        decode_stage = self.stage("vq.idx_to_zhats", type(vq).__name__, f"{self.bundle}/tokenizer")
        draw_stage = self.stage("torch.multinomial", "TorchOperator")

        def capture_sample(logits, temperature, top_k, top_p):
            result = raw_sample(logits, temperature, top_k, top_p)
            sample_stage.observe((logits,), (result,))
            self.level_sampling.append({
                "level": len(self.level_sampling) + net._lvl_first,
                "algorithm": "argmax" if temperature == 0 else "temperature_top_k_top_p_multinomial",
                "temperature": temperature, "top_k": top_k, "top_p": top_p,
                "logits": describe(logits), "sampled_codes": result.tolist()[0],
            })
            return result

        def capture_transition(level, z_hat, code_vectors):
            before = describe(z_hat)
            if not self.transitions:
                residual_stage.record["first_call"] = {"input": [before, describe(code_vectors)], "output": []}
            result = transition(level, z_hat, code_vectors)
            after, next_input = map(describe, result)
            residual_stage.record["calls"] += 1
            if not self.transitions:
                residual_stage.record["first_call"]["output"] = [after, next_input]
            self.transitions.append({"level": level, "residual_before": before,
                                     "residual_after": after, "next_level_latents": next_input})
            return result

        def capture_decode(indices, *args, **kwargs):
            result = decode_levels(indices, *args, **kwargs)
            levels = result[1]
            decode_stage.observe((indices,), tuple(levels))
            self.decoder_levels.extend({"level": n, "reconstructed_latents": describe(level)}
                                       for n, level in enumerate(levels))
            return result

        def capture_draw(weights, *args, **kwargs):
            result = multinomial(weights, *args, **kwargs)
            draw_stage.observe((weights,), (result,))
            self.draws.append({"distribution": describe(weights), "samples": describe(result),
                               "sampled_codes": result.reshape(-1).tolist()})
            return result

        def capture_attention(q, k, v, *args, **kwargs):
            result = sdpa(q, k, v, *args, **kwargs)
            attn_stage.observe((q, k, v, kwargs.get("attn_mask")), (result,))
            return result

        for obj, name, fn in (
            (net, "_sample_level_raw", capture_sample),
            (vq, "get_next_autoregressive_input", capture_transition),
            (vq, "idx_to_zhats", capture_decode),
            (torch, "multinomial", capture_draw),
            (F, "scaled_dot_product_attention", capture_attention),
        ):
            self.hooks.enter_context(patch.object(obj, name, fn))

    def install(self):
        generator, tokenizer = self.ncm.model, self.ncm.codec.vqvae
        for path in ("transformer.wte", "transformer.blocks.0.attn.c_attn",
                     "transformer.blocks.0.attn.c_proj", "transformer.ln_f"):
            self.watch(generator, path, "generator", hash_weights=True)
        for index, _ in enumerate(generator.transformer.blocks):
            self.watch(generator, f"transformer.blocks.{index}", "generator")
        for index, head in enumerate(generator.lm_heads):
            level = index + generator._lvl_first
            self.watch(generator, f"lm_heads.{index}", "generator", hash_weights=True)
            if hasattr(head, "E") and not head.trainable:
                assert torch.equal(head.E, tokenizer.vq.embeddings[level].weight)
        if generator.query_level0:
            self.weight(f"{self.bundle}/generator", "l0_queries", generator.l0_queries)
        if "level0_unigram" in self.ncm.inference:
            checkpoint_id = f"{self.bundle}/generator"
            name = "level0_unigram"
            self.weight(checkpoint_id, name, self.ncm.inference[name], serialized_path=False)
            self.weights[checkpoint_id, name]["serialized_path"] = f"inference/{name}"

        for path in ("encoder.wte", "decoder.middle_block", "decoder.output_layer"):
            self.watch(tokenizer, path, "tokenizer", hash_weights=True)
        for level in range(len(generator.levels)):
            self.watch(tokenizer, f"vq.embeddings.{level}", "tokenizer", hash_weights=True)
        self.watch_methods()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--model", choices=BUNDLES, required=True)
    parser.add_argument("--implementation", type=Path, required=True)
    parser.add_argument("--weights", type=Path, required=True)
    parser.add_argument("--gpt2-tokenizer", type=Path)
    parser.add_argument("--cases", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--batch-size", type=int, default=1)
    args = parser.parse_args()

    os.environ["TORCH_FORCE_WEIGHTS_ONLY_LOAD"] = "1"
    os.environ["HF_HUB_OFFLINE"] = "1"
    os.environ["TRANSFORMERS_OFFLINE"] = "1"
    sys.path.insert(0, str(args.implementation.resolve()))
    cases = read_cases(args.cases, args.model)[:1]
    start = time.perf_counter()
    ncm = Ncm(args.weights, args.gpt2_tokenizer)
    initialized = time.perf_counter()
    bundle = BUNDLES[args.model]
    trace = Trace(bundle, ncm)
    with trace.hooks:
        trace.install()
        observing = time.perf_counter()
        predictions, native = ncm.predict(args.model, cases, args.batch_size)
        observed = time.perf_counter()

    row = native[0]
    result = {
        "module_id": bundle,
        "execution_boundary": "one public case, batch one, CPU fp32, sandboxed diagnostic, read-only activation hooks",
        "input": {
            "case_id": row["id"], "positions": len(row["prefix_ids"]),
            "prefix_sha256": tensor_digest(torch.tensor(row["prefix_ids"], dtype=torch.int64)),
            **({"seed": row["seed"]} if "seed" in row else {}),
        },
        "timing": {"model_initialization_seconds": initialized - start,
                   "hook_installation_seconds": observing - initialized,
                   "instrumented_prediction_seconds": observed - observing},
        "peak_rss_bytes": resource.getrusage(resource.RUSAGE_SELF).ru_maxrss * 1024,
        "stages": trace.stages,
        "observed_weight_tensors": list(trace.weights.values()),
        "scale_widths": list(ncm.model.levels),
        "generator_blocks": len(ncm.model.transformer.blocks),
        "generator_width": ncm.model.config.n_embd,
        "generator_attention_heads": ncm.model.config.n_head,
        "latent_width": ncm.codec.vqvae.embed_dim,
        "level_sampling": trace.level_sampling,
        "multinomial_draws": trace.draws,
        "residual_generation_steps": trace.transitions,
        "decoder_reconstruction_steps": trace.decoder_levels,
        "decoder_raw_ids": row["raw_ids"],
        "decoder_greedy_ids": trace.greedy_ids,
        "decoder_positions_changed_from_greedy": sum(a != b for a, b in zip(row["raw_ids"], trace.greedy_ids, strict=True)),
        "prediction": predictions[0]["prediction"],
    }
    with args.output.open("x", encoding="utf-8") as stream:
        json.dump(result, stream, indent=2, ensure_ascii=False, allow_nan=False)
        stream.write("\n")


if __name__ == "__main__":
    main()
