#!/usr/bin/env python3
"""Verify the hosted receipts, then grade the frozen public XSum responses offline."""
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path
from statistics import median
import subprocess
import sys
import tarfile

ARCHIVE = Path("/data/violet/public-models/capability-atlas-01/provider")
NCM = ARCHIVE.parent / "ncm"
SCORER = Path("experiments/intelligence-modules/evaluation/score_xsum.py")
REFERENCE = NCM / "panels/references/xsum.jsonl"
NATIVE = NCM / "xsum-02/native.predictions.jsonl"
DIGESTS = {
    SCORER: "4cbe9ef1c869235c5b9be8a0c7a778dac98f034b7abb87e6e55237eafc7c139a",
    REFERENCE: "ac0696134879c6c1f5f63a7928fbf7c0aa8dc3905934495ce8c55d603e902dda",
    NATIVE: "f15ac797d310a62fbb328ff8933ed20209f74284147abe790a89b832d09bfecb",
}


def digest(data):
    return sha256(data).hexdigest()


def read(name):
    return (ARCHIVE / name).read_bytes()


def load(name):
    return json.loads(read(name))


def rows(data):
    return [json.loads(line) for line in data.splitlines()]


def verify_hosted():
    launch = load("launch.json")
    manifest = load("manifest.json")
    behavior = load("behavior.json")
    assert manifest["behavior_sha256"] == launch["behavior_sha256"] == digest(read("behavior.json"))
    assert manifest["launch_sha256"] == digest(read("launch.json"))
    assert Path(launch["build_receipt"]).name == launch["build_receipt"]
    for filename, field in {
        "violet-composite-providers": "binary_sha256", "source.tar": "source_archive_sha256",
        launch["build_receipt"]: "build_receipt_sha256", "protocol.md": "protocol_sha256",
        "source/experiments/composite/providers/src/xsum.rs": "adapted_xsum_sha256",
    }.items():
        assert launch[field] == digest(read(filename))
    with tarfile.open(ARCHIVE / "source.tar") as source:
        assert source.pax_headers.get("comment") == launch["source_revision"]
    assert launch["controls"] == {"pinned_projection": "accepted", "altered_projection": "rejected"}
    assert launch["cli_version"] == "codex-cli 0.167.1"
    assert behavior["attempts_per_id"] == 1 and behavior["concurrency"] == 4

    article_bytes = read("public-xsum.jsonl")
    assert digest(article_bytes) == manifest["public_projection_sha256"] == launch["public_projection_sha256"]
    attempts_bytes = read("attempts.jsonl")
    predictions_bytes = read("predictions.jsonl")
    assert manifest["attempts_sha256"] == digest(attempts_bytes)
    assert manifest["predictions_sha256"] == digest(predictions_bytes)
    projection, attempts, predictions = map(rows, (article_bytes, attempts_bytes, predictions_bytes))
    assert len(projection) == len(attempts) == len(predictions) == behavior["cases"] == manifest["cases"] == 8
    assert len({row["id"] for row in projection}) == 8
    statuses, errors, usage_sum = Counter(), Counter(), Counter()
    latencies, threads, model_empty, usage_rows = [], set(), 0, 0
    for ordinal, (raw, public, attempt, prediction) in enumerate(
        zip(article_bytes.splitlines(), projection, attempts, predictions, strict=True), 1
    ):
        case_id = public["id"]
        article = public["case"]["text"]
        prompt = behavior["prompt_template"].replace("{projected_article_text}", article)
        assert attempt["id"] == prediction["id"] == case_id
        assert attempt["case_ordinal"] == ordinal
        assert attempt["row_sha256"] == digest(raw)
        assert attempt["article_sha256"] == digest(article.encode())
        assert attempt["prompt_sha256"] == digest(prompt.encode())
        assert attempt["behavior_sha256"] == manifest["behavior_sha256"]
        assert attempt["launch_sha256"] == manifest["launch_sha256"]
        assert attempt["model"] == behavior["model"] == "gpt-6-luna"
        assert attempt["effort"] == behavior["effort"] == "low"
        assert attempt == load(f"attempts/atlas-xsum/{digest(case_id.encode())}.json")
        assert attempt.get("billing") is None
        statuses[attempt["status"]] += 1
        if attempt["status"] == "completed":
            text = attempt["result"]["text"]
            assert set(attempt["result"]) == {"text"}
            assert attempt["empty_model_output"] == (not text.strip())
            model_empty += int(attempt["empty_model_output"])
            assert attempt["usage"] and attempt["thread_id"]
        else:
            assert attempt["status"] in {"failed", "interrupted"}
            errors[attempt["error"]] += 1
            text = ""
        assert prediction == {"id": case_id, "prediction": {"kind": "summary", "text": text}}
        if attempt.get("elapsed_ms") is not None:
            assert attempt["elapsed_ms"] >= 0
            latencies.append(attempt["elapsed_ms"])
        if attempt.get("thread_id") is not None:
            assert attempt["thread_id"] not in threads
            threads.add(attempt["thread_id"])
        if attempt.get("usage") is not None:
            usage = attempt["usage"]
            assert usage["total_tokens"] == usage["input_tokens"] + usage["output_tokens"]
            assert usage["cached_tokens"] <= usage["input_tokens"]
            usage_sum.update({name: count for name, count in usage.items() if count is not None})
            usage_rows += 1
    assert len(list((ARCHIVE / "attempts/atlas-xsum").glob("*.json"))) == 8
    assert manifest["completed"] == statuses["completed"]
    assert manifest["failed_or_interrupted"] == statuses["failed"] + statuses["interrupted"]
    assert manifest["model_empty"] == model_empty
    start, end = load("hosted-start.json"), load("hosted-end.json")
    assert load("hosted.stdout") == manifest and not read("hosted.stderr")
    assert start["launch_sha256"] == manifest["launch_sha256"]
    assert end["exit_code"] == 0 and end["elapsed_ms"] > 0
    return {
        "source_revision": launch["source_revision"], "wrapper_revision": launch["wrapper_revision"],
        "manifest_sha256": digest(read("manifest.json")), "launch_sha256": manifest["launch_sha256"],
        "behavior_sha256": manifest["behavior_sha256"], "projection_sha256": digest(article_bytes),
        "attempts_sha256": digest(attempts_bytes), "predictions_sha256": digest(predictions_bytes),
        "statuses": dict(statuses), "errors": dict(errors), "model_empty": model_empty, "unique_threads": len(threads),
        "usage_total_observed": dict(usage_sum), "usage_rows": usage_rows, "billing": None,
        "hosted_block_wall_ms": end["elapsed_ms"],
        "case_elapsed_ms_min_median_max": [min(latencies), median(latencies), max(latencies)] if latencies else None,
    }


def main():
    if not __debug__:
        raise RuntimeError("archive verification requires enabled assertions")
    revision, = sys.argv[1:]
    source = subprocess.check_output(
        ["git", "show", f"{revision}:experiments/capability-atlas/provider/score.py"])
    if source != Path(__file__).read_bytes():
        raise ValueError("scorer wrapper differs from frozen source")
    result = verify_hosted()
    for path, expected in DIGESTS.items():
        assert digest(path.read_bytes()) == expected, f"changed scoring input: {path}"
    score_path = ARCHIVE / "scores.json"
    if score_path.exists() or (ARCHIVE / "verified.json").exists():
        raise FileExistsError("scoring outputs already exist")
    command = [sys.executable, "-B", str(SCORER), "--inputs", str(ARCHIVE / "public-xsum.jsonl"),
               "--refs", str(REFERENCE), "--prediction", f"ncm={NATIVE}", "--output", str(score_path)]
    if result["statuses"].get("completed") == 8:
        command.extend(["--prediction", f"luna={ARCHIVE / 'predictions.jsonl'}"])
    subprocess.run(command, check=True)
    score_path.chmod(0o400)
    result.update({
        "schema": "violet/atlas-luna-xsum-verified/v1", "score_revision": revision,
        "score_wrapper_sha256": digest(source), "scores_sha256": digest(score_path.read_bytes()),
        "scorer_sha256": DIGESTS[SCORER], "references_sha256": DIGESTS[REFERENCE],
        "native_predictions_sha256": DIGESTS[NATIVE],
        "complete_hosted_contrast": result["statuses"].get("completed") == 8,
    })
    result_path = ARCHIVE / "verified.json"
    with result_path.open("x") as output:
        json.dump(result, output, indent=2, sort_keys=True)
        output.write("\n")
    result_path.chmod(0o400)
    print(json.dumps(result, sort_keys=True))


if __name__ == "__main__":
    main()
