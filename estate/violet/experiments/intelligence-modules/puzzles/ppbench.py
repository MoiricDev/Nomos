"""Run the GAR author's pinned PPBench build and select its first golden rows."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys

import numpy as np

from cases import COUNT, sha, write_rows

GAR_REVISION = "bc6c7865b4b6058109d39d53d26e7ce5c069b3b7"
DATA_REVISION = "3ac6add0754f1458bf51aab160ca039667a67b38"
TRM_REVISION = "c01103738605ba39d1430519b1ee0c62f4c707f8"
VOCAB_SIZE = 439


def parse(path):
    return json.loads(path.read_text())


def replay_source(root):
    notebook = root / "gar/PPBench_data_and_training.ipynb"
    revision = subprocess.check_output(["git", "-C", str(notebook.parent), "rev-parse", "HEAD"], text=True).strip()
    if revision != GAR_REVISION:
        raise ValueError(f"wrong GAR notebook source revision: {revision}")
    code = root / "pp-source"
    code.mkdir()
    cells = parse(notebook)["cells"]
    for index, name in ((3, "build_ppbench_dataset.py"), (4, "pp_extract.js"), (5, "pp_verify.js")):
        marker, source = "".join(cells[index]["source"]).split("\n", 1)
        if marker != f"%%writefile dataset/{name}":
            raise ValueError(f"unexpected notebook cell {index}")
        (code / name).write_text(source)

    trm = root.parents[1] / "implementations/SamsungSAILMontreal/TinyRecursiveModels" / TRM_REVISION
    pkg = root / "pp-runtime/ppbench"
    pzpr = pkg / "vendor/pzprjs/dist/js/pzpr.js"
    corpus = root / "data/pp-full.jsonl"
    golden = pkg / "bundled/golden_300.jsonl"
    env = dict(os.environ, PATH=str(root / "pp-runtime/bin") + ":" + os.environ["PATH"],
               PYTHONPATH=":".join(map(str, (root / "pp-runtime", root / "dependencies", trm / "dataset"))),
               OPENBLAS_NUM_THREADS="1")
    subprocess.run([sys.executable, "-B", str(code / "build_ppbench_dataset.py"), "--source", str(corpus),
                    "--golden", str(golden), "--pzpr", str(pzpr), "--output-dir", str(root / "pp-built"),
                    "--extractor", str(code / "pp_extract.js"), "--work-dir", str(root / "pp-work"),
                    "--num-aug", "11", "--val-per-type", "100"], check=True, env=env, timeout=240)
    return {"notebook": sha(notebook), "dataset": sha(corpus), "golden": sha(golden), "pzpr": sha(pzpr),
            "trm_dataset_common": sha(trm / "dataset/common.py"),
            "builder": sha(code / "build_ppbench_dataset.py"), "extractor": sha(code / "pp_extract.js"),
            "verifier": sha(code / "pp_verify.js")}


def select(root, source_hashes):
    built = root / "pp-built"
    meta = parse(built / "test/dataset.json")
    vocab = parse(built / "vocab.json")
    ids = parse(built / "identifiers.json")
    if ((meta["vocab_size"], meta["seq_len"], meta["num_puzzle_identifiers"]) != (VOCAB_SIZE, 100, 7)
            or len(vocab) != 438 or ids != ["<blank>", "sudoku", "lightup", "nurikabe",
                                          "shakashaka", "heyawake", "tapa"]):
        raise ValueError(f"rebuilt native vocabulary dimensions differ: {meta}, {len(vocab)}, {ids}")
    test, offsets = {}, {}
    for pid in ids[1:]:
        prefix = built / f"test/gold_{pid}"
        if f"gold_{pid}" in meta["sets"]:
            test[pid] = tuple(np.load(f"{prefix}__{kind}.npy", allow_pickle=False)
                              for kind in ("inputs", "labels", "puzzle_identifiers"))
            offsets[pid] = 0
    tasks = {row["i"]: row for row in map(json.loads, (root / "pp-work/tasks_gold.jsonl").read_text().splitlines())}
    cases, keys = [], []
    with (root / "pp-work/ext_gold.jsonl").open() as records:
        for line in records:
            record = json.loads(line)
            if not record.get("complete"):
                continue
            pid, source_row = record["pid"], record["i"]
            i = offsets[pid]
            inputs, labels, names = test[pid]
            tokens, expected = inputs[i].tolist(), labels[i].tolist()
            if ids[int(names[i])] != pid:
                raise ValueError("replayed puzzle and published tokenizer case identify different types")
            differences = [pos for pos, (x, y) in enumerate(zip(tokens, expected, strict=True)) if x != y]
            if not differences:
                raise ValueError("golden case has no fillable cell")
            broken = expected.copy()
            broken[differences[0]] = tokens[differences[0]]
            case_id = f"pencil-{source_row:06}"
            cases.append({"id": case_id, "case": {"kind": "pencil_tokens", "puzzle_id": ids.index(pid), "tokens": tokens}})
            keys.append({"id": case_id, "source_row": source_row, "puzzle_type": pid, "url": tasks[source_row]["url"],
                         "good": {"kind": "pencil_solution", "tokens": expected},
                         "broken": {"kind": "pencil_solution", "tokens": broken}})
            offsets[pid] += 1
            if len(cases) == COUNT:
                break
    if len(cases) != COUNT:
        raise ValueError(f"selected only {len(cases)} golden puzzles")
    write_rows(root / "pencil.cases.jsonl", cases)
    write_rows(root / "pencil.keys.jsonl", keys)
    with (root / "pencil-selection.json").open("x") as stream:
        body = {"ppbench_revision": DATA_REVISION, "gar_revision": GAR_REVISION, "trm_revision": TRM_REVISION,
                "source_sha256": source_hashes, "vocab_sha256": sha(built / "vocab.json"),
                "cases_sha256": sha(root / "pencil.cases.jsonl"), "keys_sha256": sha(root / "pencil.keys.jsonl"),
                "test_metadata": meta, "selected_source_rows": [row["source_row"] for row in keys]}
        print(json.dumps(body, indent=2), file=stream)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("root", type=Path)
    options = cli.parse_args()
    select(options.root, replay_source(options.root))
