"""Expose only the next-token readouts of the released TTT checkpoint."""

import hashlib
import json
from math import isfinite
from pathlib import Path
import sys
from time import perf_counter

import torch
import transformers
from tokenizers import Tokenizer

CHECKPOINT = Path("/checkpoint")
CONTEXT = 48
PREFIX = 32


def digest(tensor):
    return hashlib.sha256(tensor.contiguous().numpy().tobytes()).hexdigest()


def main():
    sys.path.insert(0, str(CHECKPOINT))
    from modeling_ttt import TTTBase, TTTForCausalLM

    torch.set_num_threads(2)
    torch.set_num_interop_threads(1)
    torch.use_deterministic_algorithms(True)
    torch.manual_seed(0)

    started = perf_counter()
    tokenizer = Tokenizer.from_file(str(CHECKPOINT / "tokenizer.json"))
    bos = json.loads((CHECKPOINT / "config.json").read_text())["bos_token_id"]
    cases = []
    for line in sys.stdin:
        case = json.loads(line)
        ids = [bos, *tokenizer.encode(case["text"], add_special_tokens=False).ids]
        if len(ids) < CONTEXT:
            raise ValueError(f"{case['id']}: {len(ids)} token IDs, expected at least {CONTEXT}")
        cases.append((case["id"], ids[:CONTEXT]))
    if len(cases) != 8:
        raise ValueError("frozen input requires exactly eight articles")

    model, loaded = TTTForCausalLM.from_pretrained(
        str(CHECKPOINT), local_files_only=True, torch_dtype=torch.float32,
        output_loading_info=True,
    )
    if any(loaded[field] for field in ("missing_keys", "unexpected_keys", "mismatched_keys", "error_msgs")):
        raise ValueError(f"checkpoint did not load exactly: {loaded}")
    model.eval()
    layers = [layer for layer in model.modules() if isinstance(layer, TTTBase)]
    if len(layers) != 12 or any(layer.config is not model.config for layer in layers):
        raise ValueError("the learning-rate override would not address all twelve declared layers")
    native_rate = float(model.config.ttt_base_lr)
    if not isfinite(native_rate) or native_rate <= 0 or model.config.vocab_size != 32_000:
        raise ValueError("checkpoint configuration or vocabulary differs from the frozen protocol")

    print(json.dumps({"runtime": {"torch": torch.__version__, "transformers": transformers.__version__,
                                 "torch_threads": torch.get_num_threads(), "precision": "FP32 CPU",
                                 "layers": len(layers), "load_wall_seconds": perf_counter() - started}}))

    with torch.inference_mode():
        for index, (case_id, ids) in enumerate(cases):
            tokens = torch.tensor([ids])
            readout = {"id": case_id, "input_ids": ids, "arms": {}}
            captures = {}
            for arm, rate in (("native", native_rate), ("zero", 0.0), ("restore", native_rate)):
                model.config.ttt_base_lr = rate
                start = perf_counter()
                logits = model(input_ids=tokens, use_cache=False).logits[0].float()
                latency = perf_counter() - start
                predictions = logits[PREFIX - 1:CONTEXT - 1]
                choices = tokens[0, PREFIX:].unsqueeze(1)
                if not torch.isfinite(predictions).all():
                    raise ValueError(f"{case_id}: nonfinite output in {arm}")
                captures[arm] = predictions.clone()
                readout["arms"][arm] = {
                    "rate": rate,
                    "sha256": digest(predictions),
                    "selected": predictions.gather(1, choices).flatten().tolist(),
                    "log_partition": predictions.double().logsumexp(dim=-1).tolist(),
                    "forward_wall_seconds": latency,
                }
                if index == 0 and arm in ("native", "zero"):
                    changed = tokens.clone()
                    changed[0, -1] = (ids[-1] + 1) % model.config.vocab_size
                    swapped = model(input_ids=changed, use_cache=False).logits[0].float()
                    readout["arms"][arm]["last_input_perturbation_max_abs_error"] = (
                        logits[:-1] - swapped[:-1]
                    ).abs().max().item()
            readout["restore_equal"] = torch.equal(captures["native"], captures["restore"])
            print(json.dumps(readout, allow_nan=False), flush=True)


if __name__ == "__main__":
    main()
