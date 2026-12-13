"""Project fixed public cohorts and keep answers and future images separate."""
import argparse
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path
import sys

SURVEY = Path(__file__).resolve().parents[2] / "intelligence-modules/latents"
sys.path.insert(0, str(SURVEY))
from project_text import write

REGISTRY = Path("/data/violet/public-models")
PREVIOUS = REGISTRY / "module-survey-01/latents"
PRONTO = (REGISTRY / "implementations/connordilgren/are-lrms-easily-interpretable"
          / "3c0c004e2cec09bdb26861c4fe5e39d2b0278cfe/data/prontoqa_test.json")
GSM = PREVIOUS / "gsm8k-test.parquet"
PUSH = PREVIOUS / "lance-remote/pusht_expert_train.lance"


def digest(path):
    with path.open("rb") as source:
        return hashlib.file_digest(source, "sha256").hexdigest()


def text_cases(archive, task, source):
    first, end = 128, 176
    if task == "prontoqa_boolean":
        rows = json.loads(source.read_text())[first:end]
        previous = [row["question"] for row in json.loads(source.read_text())[:16]]
        answers = [{"True": True, "False": False}[row["answer"]] for row in rows]
    else:
        from pyarrow.parquet import ParquetFile

        table = ParquetFile(source).read()
        rows = table.slice(first, end - first).to_pylist()
        previous = table.slice(0, 16)["question"].to_pylist()
        answers = [float(row["answer"].rsplit("####", 1)[1].replace(",", "")) for row in rows]
    questions = [row["question"] for row in rows]
    if len(rows) != end - first or len(set(questions)) != len(rows) or set(questions) & set(previous):
        raise ValueError(f"duplicate, overlapping, or incomplete cohort: {task}")
    cases, refs = [], []
    for index, question, answer in zip(range(first, end), questions, answers, strict=True):
        key = f"{task}-test-{index:03d}"
        cases.append({"id": key, "case": {"kind": task, "question": question}})
        refs.append({"id": key, "answer": answer})
    write(archive / f"{task}.cases.jsonl", cases)
    write(archive / f"{task}.refs.jsonl", refs)


def world_cases(archive):
    import lance
    import numpy as np
    from project_pusht import actions_array, jpeg

    data = lance.dataset(str(PUSH))
    metadata = data.head(16384, columns=["episode_idx", "step_idx"])
    starts = np.flatnonzero(metadata["step_idx"].to_numpy() == 0)
    if len(starts) < 40:
        raise ValueError("PushT staging cannot see all 40 required episode starts")
    old_episodes = set(metadata.take(starts[:16])["episode_idx"].to_pylist())
    actions = actions_array(data.to_table(columns=["action"])["action"])
    finite_actions = actions[np.isfinite(actions).all(axis=1)]
    mean = finite_actions.mean(axis=0, dtype=np.float64)
    std = finite_actions.std(axis=0, dtype=np.float64, ddof=1)
    cases, refs = [], []
    for row_start in map(int, starts[16:40]):
        indices = list(range(row_start + 20, row_start + 41))
        rows = data.take(indices, columns=["episode_idx", "step_idx", "pixels"])
        episode = rows["episode_idx"][0].as_py()
        if (episode in old_episodes or rows["episode_idx"].to_pylist() != [episode] * 21
                or rows["step_idx"].to_pylist() != list(range(20, 41))):
            raise ValueError(f"invalid or non-disjoint PushT episode {episode}")
        frames = [jpeg(rows["pixels"][i].as_py()) for i in range(0, 21, 5)]
        normalized = ((actions[indices[:-1]] - mean) / std).reshape(4, 10)
        if not np.isfinite(normalized).all():
            raise ValueError(f"invalid actions for PushT episode {episode}")
        key = f"pusht-episode-{episode:05d}-step-020"
        cases.append({"id": key, "history": frames[:3], "past_actions": normalized[:2].tolist(),
                      "future_actions": normalized[2:].tolist()})
        refs.append({"id": key, "targets": frames[3:]})
    if len({row["id"] for row in cases}) != 24:
        raise ValueError("expected 24 distinct PushT episodes")
    write(archive / "pusht.cases.jsonl", cases)
    write(archive / "pusht.refs.jsonl", refs)
    return {"action_mean": mean.tolist(), "action_std_ddof_1": std.tolist(),
            "action_rows": len(actions), "finite_action_rows": len(finite_actions)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    args = parser.parse_args()
    archive = args.archive
    expected = {"prontoqa_boolean": "9ad2006edf9af085cb5451243b4987007e72b205063ee10b416e9698cf69c49b",
                "gsm8k_numeric": "ee7b8da9e381df27b9e3f7758a159ab2bdaa4dbaa910546cbbc47e0cb44e4f59",
                "pusht_manifest": "611be7c7b17b8fc7adea511b6693ee9cffe541ff4720fe02c7cdbed45f8400c7"}
    manifest, = (PUSH / "_versions").glob("*.manifest")
    positions = {"prontoqa_boolean": PRONTO, "gsm8k_numeric": GSM, "pusht_manifest": manifest}
    actual = {name: digest(path) for name, path in positions.items()}
    if actual != expected:
        raise ValueError(f"public source hash mismatch: {actual}")
    for task in ("prontoqa_boolean", "gsm8k_numeric"):
        text_cases(archive, task, positions[task])
    stats = world_cases(archive)
    result = {"created": datetime.now(timezone.utc).isoformat(), "source_sha256": actual,
              "projections_sha256": {path.name: digest(path) for path in sorted(archive.glob("*.jsonl"))},
              "pusht_normalization": stats}
    with (archive / "inputs.json").open("x") as output:
        json.dump(result, output, indent=2, allow_nan=False)
        output.write("\n")


if __name__ == "__main__":
    main()
