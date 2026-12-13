"""Send frozen PPBench output cells to the GAR release's independent puzzle checker."""
import argparse
import ast
import json
import os
from pathlib import Path
import re
import subprocess
from tempfile import NamedTemporaryFile


def rows(path, field):
    result = {}
    for line in path.read_text().splitlines():
        row = json.loads(line)
        if row["id"] in result:
            raise ValueError(f"duplicate ID in {path.name}: {row['id']}")
        result[row["id"]] = row if field is None else row[field]
    return result


def moves(vocab, puzzle, prediction):
    expected = puzzle["tokens"]
    proposed = prediction.get("tokens")
    if prediction.get("kind") != "pencil_solution" or not isinstance(proposed, list) or len(proposed) != len(expected):
        return None
    result = []
    for i, (before, after) in enumerate(zip(expected, proposed)):
        if type(after) is not int or after not in vocab or (before == 0) != (after == 0):
            return None
        if before == 0:
            continue
        source, target = vocab[before], vocab[after]
        if source[:2] != target[:2] or source[3:] != target[3:]:
            return None
        mark = target[2]
        y, x = divmod(i, 10)
        if mark[0] == "d":
            result.append([y, x, "anum", mark[1]])
        elif mark[0] == "B":
            result.append([y, x, "qans", 1])
        elif mark[0] == "t":
            result.append([y, x, "qans", mark[1]])
    return result


def check_engine(root, tasks):
    env = dict(os.environ)
    pkg = root / "pp-runtime"
    env["PZPR_JS"] = str(pkg / "ppbench/vendor/pzprjs/dist/js/pzpr.js")
    with NamedTemporaryFile(mode="w") as stream:
        for row in tasks:
            print(json.dumps(row), file=stream)
        stream.flush()
        result = subprocess.run([str(pkg / "nodejs_wheel/bin/node"), str(root / "pp-source/pp_verify.js"),
                                 stream.name], env=env, text=True, check=True, timeout=45,
                                capture_output=True).stdout
    match = re.search(r"label == solved:  ok=(\d+)  not_complete=(\d+)  error=(\d+)", result)
    if not match:
        raise ValueError("GAR engine did not return counts")
    ok, bad, error = map(int, match.groups())
    if ok + bad + error != len(tasks) or error:
        raise ValueError("GAR engine encountered an invalid or unrecognized case: " + result)
    return ok


def check(root, predictions):
    entries = rows(root / "pencil.cases.jsonl", "case")
    references = rows(root / "pencil.keys.jsonl", None)
    vocab = {int(token): ast.literal_eval(key)
             for key, token in json.loads((root / "pp-built/vocab.json").read_text()).items()}
    vocab[0] = None
    groups = {"known_good": {i: r["good"] for i, r in references.items()},
              "known_broken": {i: r["broken"] for i, r in references.items()}}
    groups.update({predictions_file.name: rows(predictions_file, "prediction") for predictions_file in predictions})
    scores = {}
    for name, values in groups.items():
        if set(values) != set(entries):
            raise ValueError(f"case coverage mismatch: {name}")
        work = []
        for case_id, prediction in values.items():
            commands = moves(vocab, entries[case_id], prediction)
            if commands is not None:
                reference = references[case_id]
                work.append({"pid": reference["puzzle_type"], "url": reference["url"], "sets": commands})
        scores[name] = {"cases": len(entries), "token_exact": sum(p == references[i]["good"] for i, p in values.items()),
                        "static_token_valid": len(work), "pzpr_complete": check_engine(root, work)}
    if scores["known_good"]["pzpr_complete"] != len(entries) or scores["known_broken"]["pzpr_complete"] != 0:
        raise ValueError(f"known-good and broken control check failed: {scores}")
    return scores


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("root", type=Path)
    cli.add_argument("predictions", type=Path, nargs="*")
    cli.add_argument("--out", type=Path, required=True)
    args = cli.parse_args()
    with args.out.open("x") as stream:
        print(json.dumps(check(args.root, args.predictions), indent=2), file=stream)
    args.out.chmod(0o400)
