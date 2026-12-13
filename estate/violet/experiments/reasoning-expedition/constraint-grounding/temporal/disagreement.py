"""Check every one-state valuation of the warehouse's equivalence template."""
from argparse import ArgumentParser
from hashlib import sha256
import json
from pathlib import Path
import subprocess

from project import SOURCE

TEMPLATE = ("globally ( ( prop_1 double_implies prop_2 ) implies "
            "( prop_2 double_implies prop_3 ) )")


def run(source, binary, out):
    data = source.read_bytes()
    if sha256(data).hexdigest() != SOURCE:
        raise ValueError("invalid warehouse release")
    rows = [json.loads(line) for line in data.splitlines()]
    affected = [row for row in rows if "double_implies" in row["grounded_tl"]]
    if len(affected) != 3 or {" ".join(row["grounded_tl"]) for row in affected} != {TEMPLATE}:
        raise ValueError("unexpected equivalence-template release")
    ids = [f"{mask:024x}" for mask in range(8)]
    queries = "".join(f"{ident}\t{TEMPLATE}\t{mask}\n"
                      for mask, ident in enumerate(ids)).encode("ascii")
    output = {}
    for mode in ("equivalence", "one-way"):
        argv = ["/usr/bin/bwrap", "--unshare-all", "--die-with-parent", "--clearenv",
                "--ro-bind", "/usr/lib64", "/usr/lib64", "--symlink", "usr/lib64", "/lib64",
                "--dev", "/dev", "--ro-bind", str(binary), "/candidate", "/candidate", f"--{mode}"]
        payload = subprocess.run(argv, input=queries, capture_output=True, check=True, timeout=10).stdout
        output[mode] = payload
    table = []
    for mask, ident in enumerate(ids):
        a, b, c = (bool(mask & bit) for bit in (1, 2, 4))
        # On a one-state self-loop, the outer globally operator leaves the state predicate unchanged.
        two_way = (a != b) or (b == c)
        one_way = (a and not b) or (not b or c)
        table.append({"valuation": [int(a), int(b), int(c)],
                      "equivalence_bit": int(two_way), "one_way_bit": int(one_way)})
    for mode, key in [("equivalence", "equivalence_bit"), ("one-way", "one_way_bit")]:
        expected = "".join(f"{ident}\t{row[key]}\n" for ident, row in zip(ids, table, strict=True)).encode()
        if output[mode] != expected:
            raise ValueError("native result differs from the exact Boolean check")
    result = {"schema": "violet-vltl-warehouse-operator-disagreement-v1", "source_sha256": SOURCE,
              "template_rows": len(affected), "one_state_valuations": len(table),
              "query_sha256": sha256(queries).hexdigest(),
              "predictions_sha256": {k: sha256(v).hexdigest() for k, v in output.items()},
              "differences": [row for row in table if row["equivalence_bit"] != row["one_way_bit"]]}
    with out.open("x") as file:
        json.dump(result, file, indent=2)
        file.write("\n")
    print(sha256(out.read_bytes()).hexdigest())


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("binary", type=Path)
    parser.add_argument("out", type=Path)
    args = parser.parse_args()
    run(args.source, args.binary, args.out)
