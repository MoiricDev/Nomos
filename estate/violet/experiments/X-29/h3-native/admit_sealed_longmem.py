"""Admit only the custodian's answer-free LongMemEval source release."""

from argparse import ArgumentParser
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys

HERE = Path(__file__).resolve().parent
SOURCE_SHA256 = "d6f21ea9d60a0d56f34a05b609c79c88a451d2ae03597821ea3d5a9678c3a442"
PAGER_SHA256 = "a66440df13f15400186e53b828628d55a6ffb34e6a882d9eab61f4086145e02b"


def freeze(path, data):
    with path.open("xb") as stream:
        stream.write(data)
    path.chmod(0o400)


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("release", type=Path)
    parser.add_argument("pager", type=Path)
    parser.add_argument("product", type=Path)
    args = parser.parse_args()
    release = (args.release / "manifest.json").read_bytes()
    policy = json.loads(release)
    public_data = (args.release / "longmemeval.jsonl").read_bytes()
    public_digest = sha256(public_data).hexdigest()
    if (policy["source_sha256"] != SOURCE_SHA256 or policy["input_sha256"]["longmem"] != public_digest
            or policy["longmem_count"] != 60 or policy["exact_development_session_overlap"] != 0):
        raise ValueError("source release does not match the original, disjoint LongMemEval roster")
    if sha256(args.pager.read_bytes()).hexdigest() != PAGER_SHA256:
        raise ValueError("pager binary does not match public development admission")
    aliases = [json.loads(line)["id"] for line in public_data.splitlines()]
    if len(aliases) != 60 or len(set(aliases)) != 60:
        raise ValueError("missing or duplicate custody aliases")

    args.product.mkdir(mode=0o700)
    frozen = args.product / "answer-free-custody.jsonl"
    normalized = args.product / "pager-input.json"
    pages = args.product / "pages"
    freeze(frozen, public_data)
    subprocess.run([sys.executable, "-B", str(HERE / "project_longmem.py"), "custody",
                    str(frozen), str(normalized)], check=True)
    subprocess.run([str(args.pager.resolve()), str(normalized), str(pages)], check=True)
    proof = subprocess.check_output([sys.executable, "-B", str(HERE / "verify_longmem_pages.py"),
                                     str(frozen), str(pages)])
    verification = json.loads(proof)
    if (verification["status"] != "passed" or verification["roots"] != 60
            or verification["custody_sha256"] != public_digest):
        raise ValueError("independent page readback failed to bind the custody input")
    admission = json.loads((pages / "admission.json").read_bytes())
    roots = {root["root"]: alias for root, alias in zip(admission["roots"], aliases, strict=True)}
    routes = (json.dumps(roots, indent=2) + "\n").encode()
    routing = {
        "source_sha256": SOURCE_SHA256, "answer_free_input_sha256": public_digest,
        "source_release_sha256": sha256(release).hexdigest(),
        "admission_sha256": verification["admission_sha256"],
        "arm_order_sha256": policy["input_sha256"]["order"],
        "source_session_components": policy["longmem_session_components"],
        "exact_development_session_overlap": 0,
        "routing_sha256": sha256(routes).hexdigest(),
    }
    freeze(args.product / "root-routing.json", routes)
    freeze(args.product / "bound-release.json", (json.dumps(routing, indent=2) + "\n").encode())
    freeze(args.product / "readback.json", proof)


if __name__ == "__main__":
    main()
