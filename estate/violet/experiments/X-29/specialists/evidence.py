"""Bind specialist artifacts and report terminal worker events to local Fabric."""

from argparse import ArgumentParser
from hashlib import file_digest
import json
import os
from pathlib import Path
import re
from subprocess import run


ROOT = Path(__file__).resolve().parents[3]
ARCHIVE = Path(os.environ.get("VIOLET_X29_SPECIALISTS_ARCHIVE", "/data/violet/x29-runs/specialists")).absolute()
REGISTRY = Path("/data/violet/public-models")
ATLAS = REGISTRY / "capability-atlas-01"
WSP = REGISTRY / "wsp-rust-01"
NATIVE = ARCHIVE / "native"
SCORES = ARCHIVE / "scores"
CAP = ROOT / "experiments/capability-atlas"
CODE = ROOT / "experiments/public-models/wsp-rust"
HERE = Path(__file__).resolve().parent


def digest(path):
    with path.open("rb") as stream:
        return file_digest(stream, "sha256").hexdigest()


def load(path):
    return json.loads(path.read_bytes())


def binding(path):
    if path is None or not path.is_file():
        return None
    for directory, name in ((ARCHIVE, "x29-local"), (ARCHIVE.parent, "x29-custody"), (REGISTRY, "local-registry"), (ROOT, "source")):
        if path.is_relative_to(directory):
            return {"scope": name, "path": path.relative_to(directory).as_posix(), "sha256": digest(path)}
    raise ValueError(f"unrecognized evidence path {path}")


def job_paths():
    structured = ATLAS / "structured/fixture-01"
    text = ATLAS / "latent"
    latent_grade = CAP / "latent/src/main.rs"
    xsum_grade = ROOT / "experiments/intelligence-modules/evaluation/score_xsum.py"
    coding_grade = CAP / "coding/grade.py"
    w25_grade = CODE / "grade_exercism.py"
    jobs = {
        "latent-weights": (text / "model-inputs.sha256", None, ARCHIVE / "logs/latent-weights.log"),
        "pusht": (text / "pusht.cases.jsonl", latent_grade, NATIVE / "pusht.predictions.jsonl"),
        "pusht-encode": (text / "pusht.refs.jsonl", latent_grade, NATIVE / "pusht-encode.predictions.jsonl"),
        "prontoqa_boolean": (text / "prontoqa_boolean.cases.jsonl", latent_grade, NATIVE / "prontoqa_boolean.predictions.jsonl"),
        "gsm8k-first": (NATIVE / "gsm8k-first.cases.jsonl", latent_grade, NATIVE / "gsm8k-first.predictions.jsonl"),
        "gsm8k-batch": (text / "gsm8k-chunk-00.jsonl", latent_grade, NATIVE / "gsm8k-batch.predictions.jsonl"),
        "cram-graph": (structured / "graph.cram.pairs.jsonl", CAP / "structured/analyze.py", NATIVE / "cram-graph.json"),
        "ebr-graph": (structured / "graph.cases.jsonl", CAP / "structured/analyze.py", NATIVE / "ebr-graph.json"),
        "trm-pencil": (structured / "pencil.cases.jsonl", CAP / "structured/analyze.py", NATIVE / "trm-pencil.json"),
        "xsum": (ATLAS / "ncm/panels/cases/xsum.jsonl", xsum_grade, NATIVE / "xsum/outputs.json"),
        "tinystories": (ATLAS / "ncm/panels/cases/tinystories.jsonl", CAP / "ncm/atlas.py", NATIVE / "tinystories/outputs.json"),
        "dcoder": (ATLAS / "coding/cohort/cases.jsonl", coding_grade, NATIVE / "dcoder/native-raw.jsonl"),
        "editflow": (NATIVE / "editflow/cases.jsonl", CAP / "editflow/grade.rs", NATIVE / "editflow/readback.json"),
        "w25-restore-build": (HERE / "restore-wsp.rs", None, NATIVE / "restore-wsp"),
        "w25-restore": (WSP / "fit/target.bin", HERE / "restore-wsp.rs", ARCHIVE / "logs/w25-restore.log"),
        "score-xsum": (ATLAS / "ncm/panels/cases/xsum.jsonl", xsum_grade, SCORES / "score-xsum.json"),
        "score-latent-fresh": (text / "inputs.json", latent_grade, SCORES / "latent-fresh-inputs/scores-codi-01.json"),
        "score-latent-archived": (text / "inputs.json", latent_grade, SCORES / "latent-archived-inputs/scores-codi-48.json"),
        "score-structured": (structured / "fixture.json", CAP / "structured/analyze.py", SCORES / "score-structured/result.json"),
        "score-sequence": (ATLAS / "sequence/inputs.json", CAP / "sequence/verify/src/main.rs", ARCHIVE / "logs/score-sequence.log"),
        "score-w25": (WSP / "exercism/heldout.jsonl", w25_grade, SCORES / "score-w25/scores.json"),
        "score-coding": (ATLAS / "coding/cohort/cases.jsonl", coding_grade, SCORES / "score-coding/result.json"),
        "score-coding-archived": (ATLAS / "coding/cohort/cases.jsonl", coding_grade, SCORES / "score-coding-archived/result.json"),
        "score-rust-body-archived": (ATLAS / "rust-generation/cohort/public.jsonl", CAP / "rust-generation/grade.py", SCORES / "score-rust-body-archived/result.json"),
        "score-rust-definition-archived": (ATLAS / "rust-generation/cohort/public.jsonl", CAP / "rust-generation/replay_definition.py", SCORES / "score-rust-definition-archived/result.json"),
    }
    official = ARCHIVE / "official"
    official_source = HERE / "official"
    jobs["official-stage"] = (official / "input/wmt14-sources.pickle", official_source / "drive.py",
                              official / "fixtures/fixtures.json")
    for task in ("wmt14", "lm1b", "lm1b-medium", "lm1b-large"):
        family = "wmt14" if task == "wmt14" else "lm1b"
        arms = ("release", "guided" if family == "wmt14" else "no-penalties")
        for arm in arms:
            for operation in ("infer", "score"):
                name = f"official-{operation}-{task}-{arm}"
                projection = "wmt14-references" if task == "wmt14" and operation == "score" else f"{family}-cases"
                jobs[name] = (official / f"fixtures/{projection}.json", official_source / "inside.py",
                              official / name / "outputs.json")
    for model in ("gpt2", "mamba-130m"):
        jobs[model] = (ATLAS / "sequence/shard-1.jsonl", CAP / "sequence/verify/src/main.rs",
                       NATIVE / "sequence" / model / "predictions.jsonl")
    for arm in ("baseline", "target", "sham", "restored"):
        job = f"w25-{arm}"
        jobs[job] = (WSP / "exercism/heldout.jsonl", w25_grade, NATIVE / job / "predictions.jsonl")
    return jobs


def records():
    jobs = job_paths()
    for worker in sorted((ARCHIVE / "workers").glob("*.json")):
        receipt = load(worker)
        if not isinstance(receipt.get("service_exit"), int):
            continue
        name = worker.stem
        base = re.sub(r"-retry[0-9]+$", "", name)
        dataset, evaluator, result = jobs[base]
        if base == "score-sequence" and name != base:
            result = ARCHIVE / f"logs/{name}.log"
        if name != base and base.startswith(("official-infer-", "official-score-")):
            result = ARCHIVE / "official" / name / "outputs.json"
        values = {key: receipt[key] for key in ("status", "source_revision", "memory_peak_bytes", "elapsed_seconds", "effective")
                  if key in receipt}
        values["physical_cores"] = len(receipt.get("cpu_placement", {}).get("effective_cpus", [])) or None
        values["worker"] = binding(worker)
        values["dataset"] = binding(dataset)
        values["evaluator"] = binding(evaluator)
        if receipt["status"] == "passed":
            values["result"] = binding(result)
        else:
            values["result"] = None
            logs = [(ARCHIVE / "logs" / f"{name}.{suffix}") for suffix in ("log", "stderr")]
            values["failure_logs"] = [binding(path) for path in logs if path.is_file() and path.stat().st_size]
        yield name, worker, values


def queue_history():
    directory = ARCHIVE / "queue-deferrals"
    windows = {}
    for path in sorted(directory.glob("*.json")):
        state = "deferred_by_coordinator" if "coordinator-deferral" in path.name else load(path)["status"]
        windows[path.stem] = {"status": state, "event": binding(path), "log": binding(path.with_suffix(".log"))}
    for path in sorted(directory.glob("*-wait600.log")):
        windows[path.stem] = {
            "status": "lock_wait_timed_out", "wait_seconds": 600, "log": binding(path),
            "stderr": binding(path.with_suffix(".stderr")),
        }
    return {"pre_admission": windows, "resumption_plan": binding(directory / "resume-plan.txt")}


def fabric(name, worker, values, wait, signed):
    archive = ARCHIVE / ("fabric-signed" if signed else "fabric")
    state = archive / "state"
    archive.mkdir(mode=0o700, exist_ok=True)
    log = archive / f"{name}.log"
    label = f"x29-specialists-{name}"
    campaign = ARCHIVE.parent / "telemetry"
    if signed and log.is_file():
        try:
            previous = json.loads(log.read_text().splitlines()[0])
        except (IndexError, ValueError):
            previous = {}
        if previous.get("query_visible"):
            receipt = Path(previous["receipt_path"])
            record = load(campaign / "worker-records" / f"{label}.json")
            for current, stored in (("worker", "receipt"), ("dataset", "dataset"),
                                    ("evaluator", "evaluator"), ("result", "result")):
                wanted = values[current]["sha256"] if values[current] else None
                if record.get(f"{stored}_sha256") != wanted:
                    raise ValueError(f"signed worker evidence conflicts with current input: {name}")
            if load(receipt) != previous:
                raise ValueError(f"signed local receipt changed after canonical readback: {name}")
            return "reported"
    command = [str(ROOT / "workflow/report-run"), str(worker), "--study", "X-29 native specialists",
               "--run-id", label, "--arm", name,
               "--state-dir", str(state), "--query-timeout", str(wait)]
    if signed:
        command.extend(("--campaign-dir", str(campaign)))
    for kind in ("dataset", "evaluator", "result"):
        if values[kind] is not None:
            command.extend((f"--{kind}-sha256", values[kind]["sha256"]))
    result = run(command, text=True, capture_output=True, check=False)
    log.write_text(result.stdout + result.stderr)
    if result.returncode not in (0, 2):
        raise ValueError(f"Fabric reporter rejected {name}: {result.stderr.strip()}")
    observation = json.loads(result.stdout)
    return "reported" if observation["query_visible"] else "pending_query"


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("--report", action="store_true")
    parser.add_argument("--signed", action="store_true", help="send worker events to the isolated signed deployment")
    parser.add_argument("--wait", default=2, type=int)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    values = {}
    failures = []
    for name, worker, record in records():
        if args.report:
            try:
                status = fabric(name, worker, record, args.wait, args.signed)
                print(name, status, flush=True)
            except (ValueError, OSError) as error:
                failures.append(str(error))
        for field, directory in (("fabric", "fabric"), ("fabric_signed", "fabric-signed")):
            log = ARCHIVE / directory / f"{name}.log"
            if log.is_file():
                try:
                    receipt = json.loads(log.read_text().splitlines()[0])
                    if field == "fabric_signed":
                        receipt["receipt"] = binding(Path(receipt.pop("receipt_path")))
                        receipt["status"] = "reported" if receipt["query_visible"] else "pending_query"
                    record[field] = receipt
                except (IndexError, KeyError, ValueError):
                    record[field] = {"status": "reporter_failed", "log": binding(log)}
        values[name] = record
    if args.output:
        scale_admission = {
            p.stem: {"artifact": binding(p), **load(p)}
            for p in sorted((ARCHIVE / "official").glob("scale-*-admission.json"))
        }
        with args.output.open("x") as output:
            json.dump({"schema": "violet-x29-specialist-evidence-v1", "attempts": values,
                       "queue": queue_history(), "scale_admission": scale_admission}, output, indent=2)
            output.write("\n")
    for error in failures:
        print(error, flush=True)
    if failures:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
