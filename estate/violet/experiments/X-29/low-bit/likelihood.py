"""Check native held-out text likelihood after failed answer-format readout."""

import json
import time
from pathlib import Path

import torch

from infer import model_and_tokenizer
from score import olmo_score


def main():
    out = Path("/outputs")
    start = time.monotonic()
    model, tokenizer = model_and_tokenizer("littlebit2")
    (out / "runtime.json").write_text(json.dumps({"load_s": time.monotonic() - start}) + "\n")
    cases = json.loads(Path("/inputs/cases.json").read_text())
    with torch.inference_mode(), (out / "likelihood.jsonl").open("x") as output:
        for case in cases:
            start = time.monotonic()
            bits, tokens = olmo_score(model, tokenizer, case["prefix"], case["continuation"])
            row = {
                "id": case["id"], "nll_bits": bits, "score_tokens": tokens,
                "score_bytes": len(case["continuation"].encode("utf-8")),
                "seconds": time.monotonic() - start,
            }
            output.write(json.dumps(row, allow_nan=False) + "\n")
            output.flush()


if __name__ == "__main__":
    main()
