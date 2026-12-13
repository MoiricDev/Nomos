"""Replay archive records at the Rust boundary without opening evaluator keys."""
import argparse
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path
import re
import subprocess

NATIVE = [
    ("ncm-xsum", "public/xsum-16-prefix512.jsonl", "ncm/xsum/predictions.jsonl", "ncm/xsum.lock.json", 16),
    ("ncm-xsum", "public/rust-quantifiers-6.jsonl", "ncm/xsum-quantifiers/predictions.jsonl",
     "ncm/xsum-quantifiers.lock.json", 6),
    ("ncm-tinystories", "public/tinystories-42.jsonl", "ncm/tinystories-02/predictions.jsonl",
     "ncm/tinystories-02.lock.json", 1),
    ("ncm-sudoku-easy", "public/sudoku-easy-16.jsonl", "ncm/sudoku/predictions.jsonl",
     "ncm/sudoku.lock.json", 16),
    ("luna-low-xsum", "public/xsum-16-prefix512.jsonl", "provider/predictions.jsonl",
     "provider/manifest.json", 16),
    *((module, f"other/{arm}/input.jsonl", f"other/{arm}/predictions.jsonl",
       f"other/{arm}/identity.json", count)
      for module, arm, count in [("dfm-oracle", "dfm", 15), ("mamba-130m", "mamba-130m", 9),
                                 ("gpt2", "gpt2", 9)]),
]

LATENTS = {
    "prontoqa": {"native": "coconut-prontoqa", "direct": "coconut-prontoqa-direct",
                 "zero": "coconut-prontoqa-zero", "gpt2": "gpt2-prontoqa"},
    "gsm8k": {"native": "codi-gpt2", "gpt2": "gpt2-gsm8k", "zero": "codi-gpt2-zero"},
    "pusht": {"native": "lewm-pusht", "persist": "lewm-pusht-persistence",
              "shuffled": "lewm-pusht-shuffled"},
}


def check(condition, message):
    if not condition:
        raise ValueError(message)


def load(path):
    return json.loads(path.read_bytes())


def json_lines(raw):
    return [json.loads(line) for line in raw.splitlines()]


def packed(rows):
    return b"".join((json.dumps(row, ensure_ascii=False, separators=(",", ":")) + "\n").encode()
                    for row in rows)


def save(path, raw):
    with path.open("xb") as file:
        file.write(raw)
    path.chmod(0o400)
    return path


def artifact(path):
    return {"path": str(path), "sha256": sha256(path.read_bytes()).hexdigest()}


def command(binary, *args, stdin=None):
    return subprocess.run([binary, *args], input=stdin, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                          timeout=45, check=False)


def passed(run):
    check(run.returncode == 0, f"{run.args}: {run.stderr.decode()}")
    return run.stdout


def reject(run, diagnostic):
    check(run.returncode == 1 and not run.stdout and diagnostic in run.stderr.decode(),
          f"expected rejection {diagnostic}: {run.returncode}, {run.stdout!r}, {run.stderr!r}")
    return run.stderr.decode().strip()


def replay(binary, module, cases, predictions, count, receipt=None):
    inputs, outputs = artifact(cases), artifact(predictions)
    result = json.loads(passed(command(binary, "replay", module, cases, predictions)))
    check(result == {"module": module, "validated": count} and count > 0,
          f"{module}: unexpected replay count {result}")
    check(inputs == artifact(cases) and outputs == artifact(predictions), f"{module}: bytes changed")
    row = {"module": module, "count": count, "cases": inputs, "predictions": outputs}
    if receipt:
        row["native_identity"] = artifact(receipt)
    return row


def verified_replay(binary, module, cases, predictions, count, receipt):
    identity = load(receipt)
    input_hash = next(identity[k] for k in ("input_sha256", "inputs_sha256", "cases_sha256", "public_projection_sha256")
                      if k in identity)
    output_hash = next(identity[k] for k in ("predictions_sha256", "prediction_sha256") if k in identity)
    result = replay(binary, module, cases, predictions, count, receipt)
    check(result["cases"]["sha256"] == input_hash and result["predictions"]["sha256"] == output_hash,
          f"{module}: native identity and replay bytes differ")
    return result


def project_ncm_direct(binary, archive, work):
    for label, module, cases, count in [
        ("xsum-direct", "ncm-xsum", "public/xsum-16.jsonl", 16),
        ("tinystories-direct", "ncm-tinystories", "public/tinystories-42.jsonl", 1),
    ]:
        cases = archive / cases
        native = archive / f"ncm/{label}/native.jsonl"
        receipt = archive / f"ncm/{label}.lock.json"
        identity, source = load(receipt), artifact(native)
        check(identity["input_sha256"] == artifact(cases)["sha256"]
              and identity["prediction_sha256"] == source["sha256"], f"{label}: native files changed")
        predictions = save(work / f"{label}.predictions.jsonl", packed(
            {"id": row["id"], "prediction": row["prediction"]} for row in json_lines(native.read_bytes())))
        yield {**replay(binary, module, cases, predictions, count, receipt), "source_projection": source}


def project_control(binary, archive, work):
    control = archive / "other/control"
    native_cases, native_predictions = control / "input.jsonl", control / "predictions.jsonl"
    receipt = control / "identity.json"
    identity = load(receipt)
    originals = {"cases": artifact(native_cases), "predictions": artifact(native_predictions)}
    check(originals["cases"]["sha256"] == identity["input_sha256"]
          and originals["predictions"]["sha256"] == identity["predictions_sha256"],
          "structural control bytes differ from their native identity")
    inputs, outputs = [json_lines((control / name).read_bytes())
                       for name in ("input.jsonl", "predictions.jsonl")]
    by_id = {row["id"]: row for row in outputs}
    results = []
    for module, kind in [("memory-replay", "memory_replay"), ("typed-admission-control", "typed_admission")]:
        selected = [row for row in inputs if row["case"]["kind"] == kind]
        cases = save(work / f"{module}.cases.jsonl", packed(selected))
        predictions = save(work / f"{module}.predictions.jsonl", packed(by_id[row["id"]] for row in selected))
        replayed = replay(binary, module, cases, predictions, len(selected), receipt)
        results.append({**replayed, "source_projection": originals})
    check(sum(run["count"] for run in results) == len(inputs) == len(by_id) == len(outputs),
          "structural controls were dropped during projection")
    return results


def route_sudoku(binary, work, module, cases, predictions, label):
    upstream = json_lines(predictions.read_bytes())
    expected = [{"id": row["id"], "case": row["prediction"]} for row in upstream]
    route_args = ("route", module, "sudoku-grid-checker", cases)
    routed = passed(command(binary, *route_args, predictions))
    check(json_lines(routed) == expected and len(expected) == 16, "route changed payloads, ordering or IDs")
    routed_path = save(work / f"{label}.routed.jsonl", routed)
    grids = passed(command(binary, "check-sudoku-grids", stdin=routed))
    grid_path = save(work / f"{label}.grid-validity.jsonl", grids)
    validity = json_lines(grids)
    def valid(cells):
        target = set("123456789")
        matrix = [cells[i:i + 9] for i in range(0, 81, 9)]
        groups = list(matrix) + list(zip(*matrix, strict=True))
        groups.extend("".join(row[col:col + 3] for row in matrix[start:start + 3])
                      for start in (0, 3, 6) for col in (0, 3, 6))
        return all(set(group) == target for group in groups)
    expected_validity = [{"id": row["id"], "prediction": {
        "kind": "sudoku_grid_validity", "valid": valid(row["case"]["cells"])}} for row in expected]
    check(validity == expected_validity, "grid checker disagrees with row, column and box sets")
    reverse = save(work / f"{label}.reverse-predictions.jsonl", packed(reversed(upstream)))
    check(passed(command(binary, *route_args, reverse)) == routed, "reordering changed routed rows")
    semantic = sum(row["prediction"]["valid"] for row in validity)
    clues = [row["case"]["cells"] for row in json_lines(cases.read_bytes())]
    preserved = sum(all(clue == "0" or clue == digit for clue, digit in zip(board, row["case"]["cells"], strict=True))
                    for board, row in zip(clues, expected, strict=True))
    return {"edge": [module, "sudoku-grid-checker"], "fixture": label, "validated": 16, "givens_preserved": preserved,
            "valid_grids": semantic, "invalid_grids": 16 - semantic, "reverse_order_replay": True,
            "routed": artifact(routed_path), "grid_checks": artifact(grid_path)}


def replay_classical(binary, archive, work):
    results, routes = [], []
    for receipt in sorted((archive / "puzzles").glob("*-exact-*.control.json")):
        task = receipt.name.partition("-exact-")[0]
        module = "sudoku-classical" if task == "sudoku" else "maze-classical"
        cases = receipt.parent / f"{task}.cases.jsonl"
        predictions = receipt.with_name(receipt.name.removesuffix(".control.json") + ".jsonl")
        results.append(verified_replay(binary, module, cases, predictions, 16, receipt))
        if task == "sudoku":
            routes.append(route_sudoku(binary, work, module, cases, predictions, "sudoku-extreme-classical"))

    easy = archive / "evaluation/sudoku-control-predictions.jsonl"
    if easy.is_file():
        module, cases = "sudoku-classical", archive / NATIVE[3][1]
        projected = save(work / "sudoku-easy-classical.predictions.jsonl", packed(
            {"id": row["id"], "prediction": row["prediction"]} for row in json_lines(easy.read_bytes())))
        results.append({**replay(binary, module, cases, projected, 16), "source_projection": artifact(easy)})
        routes.append(route_sudoku(binary, work, module, cases, projected, "sudoku-easy-classical"))
    return results, routes


def negative_checks(binary, archive, work):
    missing = work / "nonexistent.jsonl"
    results = {}
    for producer, consumer, diagnostic in [
        ("ncm-tinystories", "ncm-xsum", "returns story, ncm-xsum accepts article"),
        ("ncm-xsum", "ncm-xsum", "returns summary, ncm-xsum accepts article"),
        ("trm-sudoku", "sudoku-grid-checker", "returns sudoku_readout, sudoku-grid-checker accepts sudoku_solution"),
    ]:
        results[f"{producer} → {consumer}"] = reject(
            command(binary, "route", producer, consumer, missing, missing), diagnostic)
    article = {"id": "probe", "case": {"kind": "article", "text": "A title."}}
    sudoku = {"id": "probe", "case": {"kind": "sudoku_solution", "cells": "1" * 81}}
    attempt = work / "refused"
    for name, module, row, diagnostic in [
        ("nested_reference", "ncm-xsum", {**article, "case": {**article["case"], "reference": "blocked"}},
         "Additional properties"),
        ("envelope_reference", "ncm-xsum", {**article, "reference": "blocked"}, "unknown field"),
        ("pair_answer_key", "cram-sudoku-pair", {
            "id": "probe", "case": {"kind": "energy_pair", "puzzle": {
                "kind": "sudoku_board", "cells": "0" * 81, "reference": "blocked"},
                "options": [sudoku["case"], sudoku["case"]]},
        }, "Additional properties"),
        ("story_seed_type", "ncm-tinystories", {"id": "probe", "case": {"kind": "story_seed", "seed": "42"}},
         "story_seed /seed"),
    ]:
        fixture = save(work / f"{name}.jsonl", packed([row]))
        results[name] = reject(command(binary, "invoke", module, fixture, attempt, "--", "/usr/bin/false"),
                               diagnostic)
        check(not attempt.exists(), f"{name}: rejected case made it to launch")
    empty = save(work / "empty.jsonl", b"")
    results["unknown_module_empty_batch"] = reject(
        command(binary, "invoke", "unregistered-module", empty, attempt, "--", "/usr/bin/false"),
        "unknown module unregistered-module")
    check(not attempt.exists(), "an unknown module made it to launch")
    sudoku["case"]["cells"] += "\n"
    results["sudoku_trailing_newline"] = reject(
        command(binary, "check-sudoku-grids", stdin=packed([sudoku])), "sudoku_solution /cells")
    solved = [str((r * 3 + r // 3 + col) % 9 + 1) for r in range(9) for col in range(9)]
    # A swap in one column and box breaks only the rows, and vice versa.
    bad_rows, bad_cols = solved.copy(), solved.copy()
    bad_rows[0], bad_rows[9] = bad_rows[9], bad_rows[0]
    bad_cols[0], bad_cols[1] = bad_cols[1], bad_cols[0]
    # This Latin square preserves every row and column but repeats digits within boxes.
    bad_boxes = [str((r + col) % 9 + 1) for r in range(9) for col in range(9)]
    grid_cases = [{"id": name, "case": {"kind": "sudoku_solution", "cells": "".join(cells)}}
                  for name, cells in [("invalid_rows", bad_rows), ("invalid_columns", bad_cols),
                                      ("invalid_boxes", bad_boxes)]]
    negatives = save(work / "sudoku.invalid-constraints.jsonl", packed(grid_cases))
    responses = json_lines(passed(command(binary, "check-sudoku-grids", stdin=negatives.read_bytes())))
    check(responses == [{"id": row["id"], "prediction": {"kind": "sudoku_grid_validity", "valid": False}}
                        for row in grid_cases], "the checker accepted an invalid row, column or box")
    results.update({row["id"]: row["prediction"] for row in responses})
    cases, predictions = archive / NATIVE[3][1], archive / NATIVE[3][2]
    good = json_lines(predictions.read_bytes())
    for name, rows, diagnostic in [
        ("duplicate_reply", good[:-1] + [good[0]], "duplicate reply ID"),
        ("absent_id", good[:-1] + [{**good[-1], "id": "unknown"}], "missing sudoku-easy-0015"),
        ("truncated_replies", good[:-1], "request and prediction counts differ"),
    ]:
        mutated = save(work / f"{name}.jsonl", packed(rows))
        results[name] = reject(command(binary, "replay", "ncm-sudoku-easy", cases, mutated), diagnostic)
    return results


def invoke_evidence(archive, receipt, binary, build_receipt):
    worker = load(receipt)
    build = load(build_receipt)
    check(worker["status"] == "passed" and build["status"] == "passed"
          and Path(worker["command"][0]) == binary, "fresh TinyStories invocation failed or used a different binary")
    attempt = Path(worker["command"][4])
    paths = {
        "source": archive / "public/tinystories-42.jsonl",
        "requests": attempt / "requests.jsonl",
        "native_replies": attempt / "native/predictions.jsonl",
        "cli_replies": attempt / "predictions.jsonl",
        "native_trace": attempt / "native/trace.jsonl",
        "archived_replies": archive / "ncm/tinystories-02/predictions.jsonl",
        "archived_trace": archive / "ncm/tinystories-02/trace.jsonl",
    }
    stdout = receipt.with_name(receipt.name.removesuffix(".worker.json") + ".stdout")
    launcher_stdout = attempt / "launcher.stdout"
    check(load(stdout) == {"module": "ncm-tinystories", "validated": 1}
          and b"Total parameter count:" in launcher_stdout.read_bytes(),
          "launcher diagnostics contaminated the CLI's JSON response")
    read = {name: json_lines(path.read_bytes()) for name, path in paths.items()}
    check(read["requests"] == read["source"] == [
        {"id": "tinystories-seed-42", "case": {"kind": "story_seed", "seed": 42}}],
          "frozen request was not exclusively the seed")
    check(read["cli_replies"] == read["native_replies"] == read["archived_replies"], "TinyStories reply mismatch")
    check(read["native_trace"] == read["archived_trace"], "TinyStories trace mismatch")
    return {"count": 1, "unchanged_seed_and_reply": True, "native_ids_equal": True,
            "raw_tokens": len(read["native_trace"][0]["raw_ids"]), "worker": artifact(receipt),
            "build": artifact(build_receipt), "binary": artifact(binary), "source_revision": build["source_revision"],
            "cli_stdout": artifact(stdout), "launcher_stdout": artifact(launcher_stdout),
            "launcher": {p.name: artifact(p) for p in sorted(Path(worker["command"][8]).parent.glob("*.py"))},
            **{name: artifact(path) for name, path in paths.items()}}


def main():
    p = argparse.ArgumentParser(description=__doc__)
    for name in ("archive", "binary", "work", "invoke-receipt", "invoke-binary", "invoke-build-receipt",
                 "build-receipt"):
        p.add_argument("--" + name, type=Path, required=True)
    p.add_argument("--output", type=Path, required=True)
    args = p.parse_args()
    archive, binary, work = args.archive, args.binary, args.work
    work.mkdir(mode=0o700)
    results = [verified_replay(binary, name, archive / cases, archive / replies, count, archive / receipt)
               for name, cases, replies, receipt, count in NATIVE]
    results.extend(project_ncm_direct(binary, archive, work))
    prefix = archive / "public/xsum-16-prefix512.jsonl"
    lead = ({"id": row["id"], "prediction": {"kind": "summary", "text": re.split(
        r"(?<=[.!?])\s+", row["case"]["text"].strip(), maxsplit=1)[0]}}
        for row in json_lines(prefix.read_bytes()))
    lead_replay = replay(binary, "lead-sentence", prefix, save(work / "lead.predictions.jsonl", packed(lead)), 16)
    results.append({**lead_replay, "splitter_source_revision": "d2c0c3706ed2867686cb910d88ef7fb20e7b4062"})
    results.extend(project_control(binary, archive, work))
    classical, classical_routes = replay_classical(binary, archive, work)
    results.extend(classical)
    skipped = []

    for receipt in sorted((archive / "puzzles").glob("*.run.json")):
        identity = load(receipt)
        engine, task = identity["engine"], identity["task"]
        pair = engine in {"cram", "ebr"}
        module = "hrm-maze" if engine == "hrm" else f"{engine}-{task.replace('_', '-')}"
        if pair:
            module += "-pair"
        if identity["candidate_exit"] != 0 or "predictions_sha256" not in identity:
            skipped.append({"module": module, "attempt": receipt.name, "status": identity["candidate_exit"]})
            continue
        cases = receipt.parent / f"{task}.{'pairs' if pair else 'cases'}.jsonl"
        predictions = receipt.with_name(receipt.name.removesuffix(".run.json") + ".jsonl")
        results.append(verified_replay(binary, module, cases, predictions, identity["case_count"], receipt))

    for receipt in sorted((archive / "latents/runs").glob("*.worker.json")):
        task, _, suffix = receipt.name.partition("-")
        arm = suffix.partition("-")[0]
        module = LATENTS.get(task, {}).get(arm)
        if module is None:
            continue
        identity = load(receipt)
        predictions = receipt.with_name(receipt.name.removesuffix(".worker.json") + ".predictions.jsonl")
        if identity["status"] != "passed":
            skipped.append({"module": module, "attempt": receipt.name, "status": identity["status"]})
            continue
        fixture = task + ("-trace" if "-trace-" in receipt.name else "")
        cases = archive / f"latents/public/{fixture}.jsonl"
        results.append(replay(binary, module, cases, predictions, len(json_lines(cases.read_bytes())), receipt))

    legacy = archive / "observations/coding/legacy/manifest.json"
    if legacy.is_file():
        for row in load(legacy)["modules"]:
            module, cases, predictions = row["module"], archive / row["cases"], archive / row["predictions"]
            replayed = replay(binary, module, cases, predictions, row["records"], legacy)
            check(replayed["cases"]["sha256"] == row["cases_sha256"]
                  and replayed["predictions"]["sha256"] == row["predictions_sha256"],
                  f"{module}: legacy projection changed after freeze")
            results.append(replayed)

    build = load(args.build_receipt)
    check(build["status"] == "passed", "CLI binary build did not pass")
    controller_revision = subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip()
    sudoku = route_sudoku(binary, work, NATIVE[3][0], archive / NATIVE[3][1], archive / NATIVE[3][2], "sudoku-easy-ncm")
    record = {"schema": "violet/x26-module-conformance/v1", "status": "passed",
              "source_revision": build["source_revision"], "build": artifact(args.build_receipt),
              "binary": artifact(binary), "controller": artifact(Path(__file__).resolve()),
              "controller_revision": controller_revision,
              "replay_count": len(results), "total_replies": sum(row["count"] for row in results),
              "replays_by_module": dict(Counter(row["module"] for row in results)), "replays": results,
              "excluded_attempts": skipped, "sudoku_route": sudoku, "classical_sudoku_routes": classical_routes,
              "negative_checks": negative_checks(binary, archive, work),
              "live_ncm": invoke_evidence(archive, args.invoke_receipt, args.invoke_binary, args.invoke_build_receipt)}
    save(args.output, (json.dumps(record, indent=2, sort_keys=True) + "\n").encode())


if __name__ == "__main__":
    main()
