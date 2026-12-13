"""Project one public object name per clip without any annotated boxes."""
from argparse import ArgumentParser
from pathlib import Path
import os
import re
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
from project import CASE, ORIENTATIONS, digest, input_path, project, read_json, require, seal, verify, wire


LABEL = re.compile(r"[a-z0-9]+(?: [a-z0-9]+)*")


def project_names(reference, answer_free, queries, query_sha):
    verify(queries, query_sha)
    names = read_json(queries)
    require(isinstance(names, dict) and all(CASE.fullmatch(case) and isinstance(name, str)
                                           and 2 <= len(name) <= 60 and LABEL.fullmatch(name)
                                           for case, name in names.items()), "invalid released object queries")
    basis = read_json(reference / "binding.json")
    require(basis["schema"] == "violet-object-motion-binding-v1", "unexpected observation binding")
    answer_free.mkdir(mode=0o700)
    manifests = {}
    for mode in ORIENTATIONS:
        source = reference / mode
        destination = answer_free / mode
        destination.mkdir(mode=0o700)
        old = input_path(source, "clips.json")
        verify(old, basis["manifests"][mode])
        cases = read_json(old)["cases"]
        require(len(cases) == len(names) and {row["id"] for row in cases} == set(names), "query roster differs")
        rows = []
        for row in cases:
            ident = row["id"]
            rgb = input_path(source, f"{ident}.rgb")
            verify(rgb, row["rgb_sha256"])
            os.link(rgb, destination / rgb.name, follow_symlinks=False)
            rows.append({k: v for k, v in row.items() if k != "seed_ppm"} | {"query": names[ident]})
        manifest = destination / "clips.json"
        seal(manifest, wire({"schema": "violet-named-object-motion-input-v1", "cases": rows}))
        manifests[mode] = digest(manifest)
    binding = answer_free / "binding.json"
    seal(binding, wire(basis | {"manifests": manifests}))
    result = {"binding_sha256": digest(binding), "queries_sha256": query_sha, "manifests": manifests,
              "reference_sha256": digest(reference / "binding.json"), "source_count": len(names)}
    seal(answer_free / "projection.json", wire(result))
    print(wire(result).decode(), end="")


if __name__ == "__main__":
    args = ArgumentParser(description=__doc__)
    args.add_argument("key", type=Path)
    args.add_argument("key_sha")
    args.add_argument("queries", type=Path)
    args.add_argument("query_sha")
    args.add_argument("reference", type=Path)
    args.add_argument("projection", type=Path)
    a = args.parse_args()
    project(a.key, a.key_sha, a.reference, member_limit=26 * 1024 * 1024)
    project_names(a.reference, a.projection, a.queries, a.query_sha)
