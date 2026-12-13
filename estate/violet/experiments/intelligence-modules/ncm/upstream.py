#!/usr/bin/env python3
"""Replay the pinned upstream generation shard on CPU with source-only data."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import pickle
import sys
from tempfile import TemporaryDirectory

from omegaconf import OmegaConf
import torch


SHARD_SHA256 = "e1eb550123ec76601d1af9c59c2bb7a81d5ca683a662948fcb4d8164dd510c4a"


def cpu_source(path):
    script = path.read_bytes()
    if hashlib.sha256(script).hexdigest() != SHARD_SHA256:
        raise ValueError("The upstream shard differs from the pinned release")
    source = script.decode()
    source = source.replace(".cuda()", ".cpu()").replace('"cuda"', '"cpu"')
    source = source.replace(
        '    refs = pickle.load(open(os.path.join(dd, CFG.data[f"{split}_refs"]), "rb"))[:n]\n'
        '    assert len(items) == len(refs), f"{len(items)} inputs vs {len(refs)} references"\n',
        "",
    )
    source = source.replace(
        '    out = {"idxs": idxs, "hyps": hyps, "refs": [r if isinstance(r, str) else dec(r) for r in (refs[i] for i in idxs)]}',
        '    out = {"idxs": idxs, "hyps": hyps, "prefix_ids": [prefix(items[i]) for i in idxs], "raw_ids": RAW}',
    )
    source = source.replace('else:\n    for s in range(0, len(idxs), bs):',
                            'else:\n    torch.manual_seed(0)\n    for s in range(0, len(idxs), bs):')
    return source


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--model", choices=("xsum", "tinystories"), required=True)
    parser.add_argument("--implementation", type=Path, required=True)
    parser.add_argument("--weights", type=Path, required=True)
    parser.add_argument("--gpt2-tokenizer", type=Path)
    parser.add_argument("--cases", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--batch-size", type=int, default=16)
    args = parser.parse_args()

    torch.set_num_threads(4)
    os.environ["NCM_ROOT"] = str(args.implementation.resolve())
    os.environ["TORCH_FORCE_WEIGHTS_ONLY_LOAD"] = "1"
    os.environ["HF_HUB_OFFLINE"] = "1"
    os.environ["TRANSFORMERS_OFFLINE"] = "1"
    shard = args.implementation / "scripts/eval_shard.py"
    config = OmegaConf.load(args.implementation / f"config/eval/{args.model}.yaml")
    requests = [json.loads(line) for line in args.cases.read_text(encoding="utf-8").split("\n") if line]
    with TemporaryDirectory() as directory:
        temp = Path(directory)
        native_out = temp / "result.pickle"
        argv = [str(shard), "--checkpoint-dir", str(args.weights), "--data-dir", directory,
                "--config", str(temp / "config.yaml"), "--out", str(native_out)]
        if args.model == "xsum":
            if args.gpt2_tokenizer is None:
                parser.error("XSum requires a pinned local --gpt2-tokenizer")
            config.tokenizer.pre_tokenizer.model_id = str(args.gpt2_tokenizer)
            with (temp / config.data.test).open("wb") as stream:
                pickle.dump([row["case"]["text"] for row in requests], stream)
            argv += ["--n", str(len(requests)), "--bs", str(args.batch_size)]
            kind = "summary"
        else:
            config.eval.seeds = [row["case"]["seed"] for row in requests]
            argv += ["--n", "1", "--bs", "1"]
            kind = "story"
        OmegaConf.save(config, temp / "config.yaml")
        sys.argv = argv
        exec(compile(cpu_source(shard), str(shard), "exec"), {"__name__": "__main__"})
        with native_out.open("rb") as stream:
            result = pickle.load(stream)

    with args.output.open("x", encoding="utf-8") as stream:
        for index, row in zip(result["idxs"], requests, strict=True):
            output = {"id": row["id"], "prediction": {"kind": kind, "text": result["hyps"][index]},
                      "raw_ids": result["raw_ids"][index]}
            if "prefix_ids" in result:
                output["prefix_ids"] = result["prefix_ids"][index]
            elif result["seeds"][index] != row["case"]["seed"]:
                raise ValueError("Native seed order differs from request order")
            stream.write(json.dumps(output, ensure_ascii=False, separators=(",", ":")) + "\n")


if __name__ == "__main__":
    main()
