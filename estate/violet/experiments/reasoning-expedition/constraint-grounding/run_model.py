"""Use the existing pinned CPU sandbox to produce sealed experiment completions."""
from argparse import ArgumentParser
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys

from model_prompts import digest, new, verify, wire

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
sys.path.insert(0, str(ROOT/"experiments/inference-cpu/composition"))
import models_run as released

PIN = ROOT/"experiments/X-29/h2/qwen-instruct-pins.json"


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("--typed", action="store_true")
    parser.add_argument("requests", type=Path)
    parser.add_argument("requests_sha")
    parser.add_argument("venv", type=Path)
    parser.add_argument("runtime_baseline", type=Path)
    parser.add_argument("model", type=Path)
    parser.add_argument("out", type=Path)
    args = parser.parse_args()
    requests = verify(args.requests, args.requests_sha)
    rows = list(map(json.loads, requests.splitlines()))
    if not 1 <= len(rows) <= 48 or len({r["id"] for r in rows}) != len(rows):
        raise ValueError("wrong experiment stage roster")
    fields = {"id","prompt","choices"} if args.typed else {"id","prompt"}
    if any(set(r) != fields or len(r["prompt"].encode()) > 7500 for r in rows):
        raise ValueError("invalid or oversized prompt")
    revision = subprocess.check_output(["git","rev-parse","HEAD"],cwd=ROOT,text=True,timeout=5).strip()
    bridge = HERE/("typed_bridge.py" if args.typed else "model_bridge.py")
    prompt_source = HERE/("typed_options.py" if args.typed else "model_prompts.py")
    sources = released.checked_sources(revision, extra=(Path(__file__), bridge, prompt_source, PIN))
    mounts, environment, identity, _ = released.model_mounts(
        args.venv, args.runtime_baseline, released.BASELINE_WEIGHTS
    )
    pin = json.loads(PIN.read_bytes())
    checkpoint = {file:(args.model/file).resolve(strict=True) for file in pin["files"]}
    for file, path in checkpoint.items():
        if released.file_hash(path) != pin["files"][file]:
            raise ValueError(f"Qwen file changed: {file}")
    mounts = [(path, dest) for path,dest in mounts if not dest.startswith(("/checkpoint/", "/candidate/"))]
    mounts.extend((path,f"/checkpoint/{file}") for file,path in checkpoint.items())
    mounts.append((bridge, "/candidate/model_bridge.py"))
    raw, wall = released.run_sandbox(
        ["/runtime/python/bin/python3.12","-s","/candidate/model_bridge.py"], mounts, requests, environment
    )
    setup, *predictions = list(map(json.loads, raw.splitlines()))
    for sent, returned in zip(rows, predictions, strict=True):
        if returned["id"] != sent["id"] or returned["prompt_sha256"] != digest(sent["prompt"].encode()):
            raise ValueError("model response does not bind to prompt")
        if args.typed and (returned["text"] not in sent["choices"]
                           or set(returned["choice_logits"]) != set(sent["choices"])):
            raise ValueError("typed response escaped its allowed choices")
    output = b"".join(map(wire,predictions))
    if released.file_hash(checkpoint["model.safetensors"]) != pin["files"]["model.safetensors"]:
        raise ValueError("Qwen weights changed in-run")
    new(args.out,output)
    environment_pin = {k:identity[k] for k in ("python_binary_sha256","python_package_lock_sha256")}
    receipt = {"requests_sha256":args.requests_sha,"output_sha256":digest(output),"checkpoint":pin,
               "requests":len(rows),"inference_wall_ns":wall,"runtime":setup|environment_pin,"sources":sources}
    new(args.out.with_suffix(".json"),wire(receipt))
    print(sha256(output).hexdigest())


if __name__ == "__main__":
    main()
