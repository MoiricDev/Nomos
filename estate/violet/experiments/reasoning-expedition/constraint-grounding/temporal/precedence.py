"""Cross-check the wording and reference of one published temporal rule."""
from argparse import ArgumentParser
from hashlib import sha256
from itertools import combinations, product
import json
from pathlib import Path
import subprocess

from project import PROPOSITIONS, SOURCE, action_atom, trace_mask

ROW = 797
GATE_SHA = "d3c599aba0933f252db0fedf7456b949a2cf5d5739df5bbabde66d37673dcdc4"
PROPOSALS_SHA = "a7d2be4df4d37d4b7e18e8dd18a127f4c30a09ec83560de50bf815fb68292832"
LUNA_FORMULA = "globally (prop_1 implies once (prop_2))"
FORMULAS = {
    "publisher": "not prop_1 until prop_2",
    "inclusive_precedence": "( ( not prop_1 ) until prop_2 ) or globally ( not prop_1 )",
    "strict_precedence": "( ( not prop_1 ) until ( prop_2 and not prop_1 ) ) or globally ( not prop_1 )",
    "qwen": "( not prop_1 ) or ( next ( prop_2 ) )",
}


def direct(trace):
    after = len(trace)
    restricted = next((i for i, state in enumerate(trace) if state & 1), after)
    prerequisite = next((i for i, state in enumerate(trace) if state & 2), after)
    return {
        "publisher": prerequisite < after and prerequisite <= restricted,
        "inclusive_precedence": restricted == after or prerequisite <= restricted,
        "strict_precedence": restricted == after or prerequisite < restricted,
        "qwen": trace[0] & 1 == 0 or trace[min(1, len(trace) - 1)] & 2 != 0,
    }


def check(source, gate, binary, output, proposals=None):
    raw = source.read_bytes()
    if sha256(raw).hexdigest() != SOURCE or sha256(gate.read_bytes()).hexdigest() != GATE_SHA:
        raise ValueError("source or sealed model gate does not match its pin")
    rows = [json.loads(line) for line in raw.splitlines()]
    [row] = [row for row in rows if row["id"] == ROW]
    ident = sha256(f"violet-vltl-lifted-v1\0{ROW}".encode()).hexdigest()[:24]
    if (" ".join(row["grounded_tl"]) != FORMULAS["publisher"]
            or f"{ident}\tadmitted\t{FORMULAS['qwen']}" not in gate.read_text().splitlines()):
        raise ValueError("unexpected benchmark formula or admitted proposal")
    traces = [trace for length in range(1, 5) for trace in product(range(4), repeat=length)]
    checked = {trace: direct(trace) for trace in traces}
    queries, expected = [], []
    for index, (trace, readings) in enumerate(checked.items()):
        states = ",".join(map(str, trace))
        for name, formula in FORMULAS.items():
            key = f"{index}-{name}"
            queries.append(f"{key}\t{formula}\t{states}\n")
            expected.append(f"{key}\t{int(readings[name])}\n")
    argv = ["/usr/bin/bwrap", "--unshare-all", "--die-with-parent", "--clearenv",
            "--ro-bind", "/usr/lib64", "/usr/lib64", "--symlink", "usr/lib64", "/lib64", "--dev", "/dev",
            "--ro-bind", str(binary), "/candidate", "/candidate", "--equivalence"]
    data = "".join(queries).encode("ascii")
    result = subprocess.run(argv, input=data, capture_output=True, timeout=10, check=True).stdout
    if result != "".join(expected).encode("ascii"):
        raise ValueError("native formulas disagree with the direct first-event comparisons")
    comparisons = {}
    for a, b in combinations(FORMULAS, 2):
        disagreements = [trace for trace, flags in checked.items() if flags[a] != flags[b]]
        comparisons[f"{a}:{b}"] = {"differences": len(disagreements), "first": disagreements[0]}
    atoms = {action_atom(value): PROPOSITIONS[prop] for prop, value in row["prop_dict"].items()}
    pair = {label: tuple(map(int, trace_mask(row[label], atoms).split(",")))
            for label in ("good_trace", "bad_trace")}
    common_failure = next(trace for trace, flags in checked.items()
                          if flags["qwen"] and not any(flags[key] for key in FORMULAS if key != "qwen"))
    record = {"schema": "violet-vltl-publisher-precedence-scope-v1", "row": ROW, "formula_cases": FORMULAS,
              "input_sha256": sha256(data).hexdigest(), "native_output_sha256": sha256(result).hexdigest(),
              "source_sha256": SOURCE, "qwen_gate_sha256": GATE_SHA, "trace_count": len(traces),
              "native_matches": len(expected), "comparisons": comparisons,
              "released_pair": {label: {"trace": trace, "acceptance": checked[trace]} for label, trace in pair.items()},
              "first_qwen_only_acceptance": {"trace": common_failure, "acceptance": checked[common_failure]}}
    if proposals is not None:
        data = proposals.read_bytes()
        if sha256(data).hexdigest() != PROPOSALS_SHA:
            raise ValueError("proposals do not match the sealed model outputs")
        [luna] = [item for item in map(json.loads, data.splitlines())
                  if item["arm"] == "luna" and item["id"] == ident]
        if luna["delivery"] != "delivered" or luna["text"].strip() != LUNA_FORMULA:
            raise ValueError("unexpected Luna proposal for precedence row")
        def past_scope(trace):
            seen = 0
            for state in trace:
                seen |= state & 2
                if state & 1 and not seen:
                    return False
            return True
        if any(past_scope(trace) != flags["inclusive_precedence"] for trace, flags in checked.items()):
            raise ValueError("past-time check differs from inclusive precedence")
        record["luna_scope_check"] = {"proposals_sha256": PROPOSALS_SHA, "sealed_formula": LUNA_FORMULA,
                                      "assume_once_includes_current_state": True,
                                      "matched_inclusive_precedence": len(checked),
                                      "protocol_rejection_retained": "vocabulary"}
    with output.open("x") as stream:
        json.dump(record, stream, indent=2)
        stream.write("\n")
    print(sha256(output.read_bytes()).hexdigest())


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    for name in ("source", "gate", "binary", "output"):
        parser.add_argument(name, type=Path)
    parser.add_argument("--proposals", type=Path)
    args = parser.parse_args()
    check(args.source, args.gate, args.binary, args.output, args.proposals)
