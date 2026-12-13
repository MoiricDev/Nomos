"""Run the published PyTorch module, matched local scores, and rate-head intervention."""

from hashlib import sha256
import json
from pathlib import Path
import sys
from time import monotonic
from unittest.mock import patch

import numpy as np
import sentencepiece as spm
import torch

from editflows import (
    CubicKappaSchedule, DataBatch, EditFlow, EquiLengthUniformTokenDistribution,
    LogRate, TokenWiseMixturePath,
)
from editflows.llama import LlamaWithHead


OPS = ("ins", "sub", "del")
PREFIX = "ema_model.ema_model."


def digest(*tensors):
    return sha256(b"".join(t.detach().contiguous().numpy().tobytes() for t in tensors)).hexdigest()


def case_logits(model, cases):
    start = monotonic()
    result = []
    for row in cases:
        tokens = torch.tensor(row["tokens"])
        rates = model(DataBatch.from_sequences([tokens]), torch.tensor([0.95]))
        assert torch.isfinite(rates.log_lambdas).all() and torch.isfinite(rates.Q_logits).all()
        result.append(rates)
    return result, monotonic() - start


def masks(tokens, ordinary, size):
    n = len(tokens)
    allowed = torch.zeros((3, n, size), dtype=torch.bool)
    allowed[0, :, ordinary] = True
    allowed[1, 1:, ordinary] = True
    allowed[1, torch.arange(n), tokens] = False
    allowed[2, 1:, 0] = True  # Deletion uses a sentinel score column.
    return allowed


def native_scores(rates, size):
    content = rates.Q_logits.log_softmax(dim=-1) + rates.log_lambdas[:2, :, None]
    delete = torch.full((1, content.shape[1], size), -torch.inf)
    delete[0, :, 0] = rates.log_lambda_del
    return torch.cat([content, delete])


def bigram_scores(tokens, log_p, allowed):
    end = len(log_p) - 1
    prev = torch.cat([tokens[:1], tokens[:-1]])
    next_ = torch.cat([tokens[1:], tokens.new_tensor([end])])
    cross = log_p[tokens, next_]
    through = log_p[prev, tokens] + cross
    insert = log_p[tokens, :end] + log_p[:end, next_].T - cross[:, None]
    substitute = log_p[prev, :end] + log_p[:end, next_].T - through[:, None]
    delete = torch.full_like(insert, -torch.inf)
    delete[:, 0] = log_p[prev, next_] - through
    scores = torch.stack((insert, substitute, delete)).masked_fill(~allowed, -torch.inf)
    return scores - scores.flatten(start_dim=1).logsumexp(dim=-1)[:, None, None]


def ranked(scores, eligible):
    _, length, size = scores.shape
    flat = scores.masked_fill(~eligible, -torch.inf).flatten()
    actions = []
    for index in torch.argsort(flat, descending=True, stable=True)[:5].tolist():
        operation, rest = divmod(index, length * size)
        position, token = divmod(rest, size)
        assert torch.isfinite(flat[index])
        actions.append((OPS[operation], position, token if operation < 2 else -1))
    return actions


def sample(model, tokenizer, out):
    bos = tokenizer.bos_id()
    rng = torch.Generator().manual_seed(55)
    noise = EquiLengthUniformTokenDistribution(vocab_size=tokenizer.vocab_size(), seq_len=100, bos_token=bos)
    flow = EditFlow(probability_path=TokenWiseMixturePath(CubicKappaSchedule()), bos_token=bos)
    counts = []
    original = LogRate.sample_euler_ops

    def traced(rate, h, *, generator):
        operations = original(rate, h, generator=generator)
        counts.append(operations.op_masks.sum(dim=1).tolist())
        return operations

    start = monotonic()
    with patch.object(LogRate, "sample_euler_ops", traced):
        states = flow.sample_flow_euler(model, x_0=noise.sample(1, generator=rng), n_steps=100, generator=rng)
    elapsed = monotonic() - start
    sequences = [state.x.tolist() for state in states]
    assert len(counts) == 100 and len(sequences) == 101 and all(seq[0] == bos for seq in sequences)
    trajectory = [
        {"step": i, "tokens": tokens, "attempted_edits": dict(zip(OPS, ([0, 0, 0] if i == 0 else counts[i - 1])))}
        for i, tokens in enumerate(sequences)
    ]
    (out / "trajectory.jsonl").write_text("".join(json.dumps(row) + "\n" for row in trajectory))
    decoded = tokenizer.decode(sequences[-1])
    (out / "sample.txt").write_text(decoded + "\n")
    lengths = list(map(len, sequences))
    return {
        "seed": 55, "steps": 100, "forward_wall_seconds": elapsed,
        "start_length": lengths[0], "end_length": lengths[-1], "min_length": min(lengths),
        "max_length": max(lengths), "length_changes": sum(a != b for a, b in zip(lengths, lengths[1:])),
        "attempted_edits": dict(zip(OPS, map(sum, zip(*counts)))),
    }


@torch.inference_mode()
def main(checkpoint_path, cases_path, bigram_path, out):
    torch.set_num_threads(6)
    torch.set_num_interop_threads(1)
    assert torch.serialization.get_unsafe_globals_in_checkpoint(checkpoint_path) == []
    start = monotonic()
    checkpoint = torch.load(checkpoint_path, map_location="cpu", weights_only=True, mmap=True)
    config = dict(checkpoint["config"]["task"]["model"])
    assert config.pop("_target_") == "editflows.llama.LlamaWithHead"
    assert config == dict(vocab_size=1024, hidden_size=1024, num_hidden_layers=12,
                          num_attention_heads=16, max_seq_len=128, max_log_lambda=10.0)
    assert checkpoint["config"]["task"]["noise"]["seq_len"] == 100
    tokenizer = spm.SentencePieceProcessor(model_proto=checkpoint["tokenizer"])
    vocab = tokenizer.vocab_size()
    assert vocab == config["vocab_size"]
    bos = tokenizer.bos_id()
    ordinary = sorted(set(range(vocab)) - {bos, tokenizer.eos_id(), tokenizer.pad_id(), tokenizer.unk_id()})
    model = LlamaWithHead(**config).eval()
    weights = {
        k.removeprefix(PREFIX): v for k, v in checkpoint["state_dict"].items()
        if k.startswith(PREFIX)
    }
    model.load_state_dict(weights, strict=True)
    assert all(param.dtype == torch.float32 for param in model.parameters())
    load_seconds = monotonic() - start
    parameters = sum(param.numel() for param in model.parameters())
    cases = [json.loads(row) for row in cases_path.read_text().splitlines()]
    assert len(cases) == 18 and all(row["tokens"][0] == bos for row in cases)
    action_masks = [masks(torch.tensor(row["tokens"]), ordinary, vocab) for row in cases]

    full, full_seconds = case_logits(model, cases)
    head = model.lambda_head[2]
    original = [head.weight.clone(), head.bias.clone()]
    edited_digest = {}
    for name, parameter, saved in zip(("weight", "bias"), (head.weight, head.bias), original):
        parameter.copy_(saved[[2, 1, 0]])
        edited_digest[name] = digest(parameter)
    swapped, swap_seconds = case_logits(model, cases)
    for parameter, saved in zip((head.weight, head.bias), original):
        parameter.copy_(saved)
    restored, restore_seconds = case_logits(model, cases)

    log_error = max(
        (base.log_lambdas[[2, 1, 0]] - other.log_lambdas).abs().max().item()
        for base, other in zip(full, swapped)
    )
    symbol_error = max(
        (base.Q_logits - other.Q_logits).abs().max().item() for base, other in zip(full, swapped)
    )
    assert log_error <= 1e-5 and symbol_error <= 1e-5
    assert all(
        torch.equal(before.log_lambdas, after.log_lambdas) and torch.equal(before.Q_logits, after.Q_logits)
        for before, after in zip(full, restored)
    )
    assert torch.equal(head.weight, original[0]) and torch.equal(head.bias, original[1])

    log_p = torch.from_numpy(np.load(bigram_path, allow_pickle=False))
    rankings = []
    for row, pool, base, other in zip(cases, action_masks, full, swapped):
        tokens = torch.tensor(row["tokens"])
        for arm, scores in (
            ("full", native_scores(base, vocab)), ("swap", native_scores(other, vocab)),
            ("bigram", bigram_scores(tokens, log_p, pool)),
        ):
            for rank, action in enumerate(ranked(scores, pool), start=1):
                rankings.append((row["id"], arm, rank, *action))
    (out / "predictions.tsv").write_text("".join("\t".join(map(str, row)) + "\n" for row in rankings))
    (out / "model.json").write_text(json.dumps({
        "checkpoint_step": checkpoint["global_step"], "parameters": parameters,
        "torch": torch.__version__, "sentencepiece": spm.__version__, "architecture": config,
        "load_wall_seconds": load_seconds,
        "native_forward_wall_seconds": {"full": full_seconds, "swap": swap_seconds, "restore": restore_seconds},
        "rated_actions": [pool.sum(dim=(1, 2)).tolist() for pool in action_masks],
        "rank_input_counts": {"per_arm": len(cases), "total": 3 * len(cases)},
        "intervention": {
            "tensors": {
                f"{PREFIX}lambda_head.2.{name}": {
                    "shape": list(saved.shape), "dtype": str(saved.dtype), "original_sha256": digest(saved),
                    "swapped_sha256": edited_digest[name], "restored_sha256": digest(parameter),
                }
                for name, saved, parameter in zip(("weight", "bias"), original, (head.weight, head.bias))
            },
            "log_rate_max_abs_error_vs_permutation": log_error,
            "symbol_logits_max_abs_error": symbol_error,
            "restored_outputs_bit_equal": True,
            "output_sha256": {
                arm: digest(*(t for rate in rates for t in (rate.log_lambdas, rate.Q_logits)))
                for arm, rates in (("full", full), ("swap", swapped), ("restored", restored))
            }
        },
        "sample": sample(model, tokenizer, out),
    }, indent=2) + "\n")


if __name__ == "__main__":
    main(*map(Path, sys.argv[1:]))
