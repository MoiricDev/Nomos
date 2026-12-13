"""Bind the legacy TF image and exact source to two offline numerical checks."""

from argparse import ArgumentParser
from hashlib import file_digest, sha256
import json
import math
from pathlib import Path
import subprocess

HERE = Path(__file__).resolve().parent


def hash_file(path):
    with path.open("rb") as stream:
        return file_digest(stream, "sha256").hexdigest()


def compare(pair, *, record_zero=False):
    proposed = pair["proposed"]
    reference = pair["reference"]
    for matrix in (proposed, reference):
        assert len(matrix) == 8 and all(len(row) == 8 for row in matrix)
        assert all(math.isfinite(x) for row in matrix for x in row)
    scale = max(abs(x) for row in reference for x in row)
    if record_zero and scale == 0.0:
        assert all(value == 0.0 for row in proposed for value in row)
        return {"reference_max_abs": scale, "status": "uninformative_zero_gradient"}
    assert scale > 0.0

    def error(matrix):
        return max(((x - y) / scale) ** 2 for a, b in zip(matrix, reference) for x, y in zip(a, b))

    actual = error(proposed)
    sham = error(proposed[1:] + proposed[:1])
    assert actual <= 1e-10 and sham > 1e-10
    return {"reference_max_abs": scale, "max_scaled_squared_error": actual,
            "rotated_rows_scaled_squared_error": sham, "passed": True}


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("revision")
    parser.add_argument("--label", default="eprop")
    parser.add_argument("--fallback", action="store_true")
    args = parser.parse_args()
    stage = args.archive / "stage/eprop"
    pin = json.loads((HERE / "inputs.json").read_text())
    manifest = stage / "tensorflow-oci/manifest.json"
    assert hash_file(manifest) == pin["image_manifest_sha256"]
    image = json.loads(manifest.read_text())
    for layer in image["layers"]:
        expected = layer["digest"].split(":")[1]
        assert hash_file(stage / "tensorflow-oci" / expected) == expected
    staged = json.loads((stage / "eprop-pins.json").read_text())
    assert staged["source_sha256"] == pin["source_sha256"]
    assert staged["layers"] == image["layers"]
    assets = [(HERE / "author_checks.py", "author_checks.py")]
    for name, digest in pin["source_sha256"].items():
        path = stage / name
        assert hash_file(path) == digest
        assets.append((path, name))

    argv = ["/usr/bin/bwrap", "--unshare-all", "--unshare-user", "--disable-userns", "--new-session",
            "--die-with-parent", "--clearenv", "--cap-drop", "ALL", "--ro-bind",
            str(stage / "tensorflow-rootfs"), "/", "--proc", "/proc", "--dev", "/dev", "--tmpfs", "/tmp",
            "--dir", "/tmp/case", "--dir", "/tmp/case/Figure_3_and_S7_e_prop_tutorials",
            "--setenv", "HOME", "/tmp", "--setenv", "PYTHONNOUSERSITE", "1",
            "--setenv", "OMP_NUM_THREADS", "2", "--setenv", "MKL_NUM_THREADS", "2",
            "--setenv", "TF_CPP_MIN_LOG_LEVEL", "2", "--setenv", "TF_NUM_INTRAOP_THREADS", "2",
            "--setenv", "TF_NUM_INTEROP_THREADS", "1", "--chdir", "/tmp/case"]
    for source, name in assets:
        argv.extend(("--ro-bind", str(source), "/tmp/case/" + name))
    argv.extend(("--", "/usr/bin/python3", "-B", "author_checks.py"))
    if args.fallback:
        argv.append("fallback")
    result = subprocess.run(argv, capture_output=True, timeout=36, check=False)
    (args.archive / f"{args.label}.stderr").open("xb").write(result.stderr)
    result.check_returncode()
    (args.archive / f"{args.label}-raw.json").open("xb").write(result.stdout)
    raw = json.loads(result.stdout)
    assert raw["tensorflow"] == "1.15.5"
    summary = {"candidate_revision": args.revision, "protocol_sha256": hash_file(HERE / "protocol.md"),
               "runner_sha256": hash_file(Path(__file__)), "raw_sha256": sha256(result.stdout).hexdigest(),
               "source": pin, "python": raw["python"], "tensorflow": raw["tensorflow"]}
    if args.fallback:
        prior_path = args.archive / "eprop-corrected-raw.json"
        prior_sha = "aa37f3c447b9a7484d7f6c8a24ddb89588b1837e71fd5512ea84aaa3fbe86939"
        assert hash_file(prior_path) == prior_sha
        prior = json.loads(prior_path.read_text())
        summary["prior_raw_sha256"] = prior_sha
        summary["factorization"] = compare(prior["factorization"])
        by_seed = raw["symmetric_by_seed"]
        assert set(by_seed) == {str(seed) for seed in range(1338, 1344)}
        by_seed = {"1337": prior["symmetric"], **by_seed}
        scores = {seed: compare(pair, record_zero=True) for seed, pair in by_seed.items()}
        summary["symmetric_by_seed"] = scores
        verdict = any(score.get("passed") for score in scores.values())
        summary["symmetric_informative_comparison"] = verdict
    else:
        summary["factorization"] = compare(raw["factorization"])
        summary["symmetric"] = compare(raw["symmetric"])
        verdict = True
    (args.archive / f"{args.label}-summary.json").open("x").write(json.dumps(summary, indent=2) + "\n")
    assert verdict, "symmetric confirmation requires a nonzero reference gradient"


if __name__ == "__main__":
    main()
