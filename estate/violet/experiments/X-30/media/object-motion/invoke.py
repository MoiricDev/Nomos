"""Execute both orientations in separate answer-free sandboxes."""
from argparse import ArgumentParser
from importlib.util import module_from_spec, spec_from_file_location
from pathlib import Path
import re
import subprocess
import sys
from tempfile import TemporaryFile
from time import monotonic

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from media import digest, input_path, read_json, seal, verify, wire

LIMIT = 256 * 1024


def run(binary, binary_sha, projection, binding_sha, output):
    verify(binary, binary_sha)
    binding = projection / "binding.json"
    verify(binding, binding_sha)
    trace = read_json(binding)
    if trace["schema"] != "violet-object-motion-binding-v1" or set(trace["manifests"]) != {"forward", "reverse"}:
        raise ValueError("invalid projection bindings")
    spec = spec_from_file_location("violet_offline", HERE.parents[2] / "local-benchmarks/run.py")
    offline = module_from_spec(spec)
    spec.loader.exec_module(offline)
    output.mkdir(mode=0o700)
    receipts = {}
    for mode in ("forward", "reverse"):
        visible = projection / mode
        manifest = input_path(visible, "clips.json")
        manifest_sha = trace["manifests"][mode]
        verify(manifest, manifest_sha)
        roster = read_json(manifest)["cases"]
        mounts = [(binary, "/candidate/tracker"), (manifest, "/input/clips.json")]
        for row in roster:
            if not re.fullmatch(r"case-[0-9]{3}", row["id"]):
                raise ValueError("invalid case filename")
            name = row["id"] + ".rgb"
            path = input_path(visible, name)
            verify(path, row["rgb_sha256"])
            mounts.append((path, "/input/" + name))
        command = ["/candidate/tracker", "/input", manifest_sha]
        argv = offline.sandbox_argv(command, mounts, dev_null=True)
        with TemporaryFile() as stdout, TemporaryFile() as stderr:
            started = monotonic()
            p = subprocess.run(argv, stdout=stdout, stderr=stderr, env={}, timeout=105)
            seconds = monotonic() - started
            stdout.seek(0)
            stderr.seek(0)
            errors = stderr.read(8193)
            data = stdout.read(LIMIT + 1)
        seal(output / f"{mode}.stderr", errors)
        if p.returncode != 0 or len(data) > LIMIT or len(data.splitlines()) != len(roster):
            raise ValueError(f"{mode} candidate incomplete or oversized: exit {p.returncode}")
        path = output / f"{mode}.jsonl"
        seal(path, data)
        receipts[mode] = {"manifest_sha256": manifest_sha, "prediction_sha256": digest(path),
                          "seconds": seconds, "count": len(roster)}
    receipt = {"schema": "violet-object-motion-inference-v1", "binding_sha256": binding_sha,
               "binary_sha256": binary_sha, "invoke_sha256": digest(Path(__file__).resolve()),
               "sandbox_sha256": digest(Path(spec.origin)), "orientations": receipts}
    seal(output / "receipt.json", wire(receipt))
    print(wire(receipt).decode(), end="")


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("binary_sha")
    parser.add_argument("projection", type=Path)
    parser.add_argument("binding_sha")
    parser.add_argument("output", type=Path)
    a = parser.parse_args()
    run(a.binary, a.binary_sha, a.projection, a.binding_sha, a.output)
