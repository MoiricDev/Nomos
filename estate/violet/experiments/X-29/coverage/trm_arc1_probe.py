"""Compare reconstructed and blank identifiers with the pinned ARC Prize TRM."""

import argparse
import hashlib
import json
from pathlib import Path
from time import perf_counter


def prepare(input_dir, output):
    mapping_file = input_dir / "identifiers.json"
    admission = json.loads((input_dir / "result.json").read_text())
    mapping_sha256 = hashlib.sha256(mapping_file.read_bytes()).hexdigest()
    if not admission["row_count_matches"] or mapping_sha256 != admission["mapping_sha256"]:
        raise ValueError("task identifier reconstruction failed admission")

    cases = json.loads((input_dir / "arc-agi_evaluation_challenges.json").read_text())
    ids = sorted(name for name, case in cases.items() if len(case["test"]) == 1)[:8]
    if len(ids) != 8:
        raise ValueError("eight released evaluation tasks are required")
    rows = [
        {
            "id": name,
            "puzzle_identifier": admission["reference_ids"][name],
            "input": cases[name]["test"][0]["input"],
        }
        for name in ids
    ]
    output.write_text(json.dumps(rows, indent=2) + "\n")


def predict(input_path, output):
    import numpy as np
    import torch
    import yaml

    from dataset.build_arc_dataset import arc_grid_to_np, np_grid_to_seq_translational_augment
    from evaluators.arc import _crop
    from models.recursive_reasoning.trm import TinyRecursiveReasoningModel_ACTV1

    torch.set_num_threads(4)
    torch.set_num_interop_threads(1)
    torch.manual_seed(0)
    started = perf_counter()
    rows = json.loads(input_path.read_text())
    assert len(rows) == 8 and len({row["id"] for row in rows}) == 8

    state = torch.load("/weights/checkpoint", map_location="cpu", weights_only=True, mmap=True)
    state = state.get("state_dict", state)
    state = {
        name.removeprefix("_orig_mod.").removeprefix("model."): tensor
        for name, tensor in state.items()
    }
    assert tuple(state["inner.puzzle_emb.weights"].shape) == (876406, 512)
    assert state["inner.embed_tokens.embedding_weight"].shape[0] == 12

    config = yaml.safe_load(Path("/weights/config.yaml").read_text())["arch"]
    arch = {key: value for key, value in config.items() if key not in {"name", "loss"}}
    arch.update(
        batch_size=2,
        seq_len=900,
        vocab_size=12,
        num_puzzle_identifiers=876406,
        forward_dtype="float32",
    )
    assert arch["halt_max_steps"] == 16
    model = TinyRecursiveReasoningModel_ACTV1(arch).eval()
    model.load_state_dict(state, strict=True)
    del state
    load_seconds = perf_counter() - started

    with torch.inference_mode(), output.open("x") as stream:
        for row in rows:
            started = perf_counter()
            input_grid = arc_grid_to_np(row["input"])
            sequence, _ = np_grid_to_seq_translational_augment(
                input_grid, np.zeros((1, 1), dtype=np.uint8), do_translation=False
            )
            batch = {
                "inputs": torch.from_numpy(np.stack((sequence, sequence))).to(torch.int32),
                "puzzle_identifiers": torch.tensor([row["puzzle_identifier"], 0], dtype=torch.int32),
            }
            carry = model.initial_carry(batch)
            snapshots = {}
            for step in range(1, 17):
                carry, result = model(carry, batch)
                if step in (1, 16):
                    tokens = result["logits"].argmax(-1).cpu().numpy()
                    snapshots[str(step)] = {
                        "reconstructed": _crop.py_func(tokens[0]).tolist(),
                        "blank": _crop.py_func(tokens[1]).tolist(),
                    }
            assert carry.steps.tolist() == [16, 16] and carry.halted.tolist() == [True, True]
            stream.write(json.dumps({
                "id": row["id"],
                "predictions": snapshots,
                "load_seconds": load_seconds,
                "paired_inference_seconds": perf_counter() - started,
            }) + "\n")
            stream.flush()


def grade(input_dir, output):
    expected = json.loads((input_dir / "arc-agi_evaluation_solutions.json").read_text())
    fixtures = json.loads((input_dir / "fixtures.json").read_text())
    rows = [json.loads(line) for line in (input_dir / "predictions.jsonl").read_text().splitlines()]
    expected_ids = [row["id"] for row in fixtures]
    prediction_ids = [row["id"] for row in rows]
    if prediction_ids != expected_ids[:len(rows)]:
        raise ValueError("predictions do not match the frozen task order")
    totals = {arm: 0 for arm in ("depth1_reconstructed", "depth1_blank", "depth16_reconstructed", "depth16_blank", "identity")}
    per_case = []
    for row, fixture in zip(rows, fixtures):
        target, = expected[row["id"]]
        comparisons = {
            f"depth{step}_{arm}": grid == target
            for step, arms in row["predictions"].items()
            for arm, grid in arms.items()
        }
        comparisons["identity"] = fixture["input"] == target
        for arm, correct in comparisons.items():
            totals[arm] += int(correct)
        per_case.append({"id": row["id"], "exact": comparisons})
    output.write_text(json.dumps({
        "complete": len(rows) == len(fixtures),
        "score_denominator": len(rows),
        "frozen_tasks": expected_ids,
        "exact": totals,
        "cases": per_case,
    }, indent=2) + "\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=("prepare", "predict", "grade"))
    parser.add_argument("input", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    {"prepare": prepare, "predict": predict, "grade": grade}[args.command](args.input, args.output)


if __name__ == "__main__":
    main()
