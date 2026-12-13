"""Stage the frozen Text8 split without exposing clean targets to inference."""

from hashlib import sha256
import json
from pathlib import Path
import random
import sys
from zipfile import ZipFile

import numpy as np
import sentencepiece as spm
import torch


def main(archive, out):
    checkpoint = torch.load(
        archive / "text8.ckpt", weights_only=True, map_location="cpu", mmap=True,
    )
    tokenizer = spm.SentencePieceProcessor(model_proto=checkpoint["tokenizer"])
    with ZipFile(archive / "text8.zip") as zip_file:
        text = zip_file.read("text8")
    assert len(text) == 100_000_000
    lines = [text[i:i + 4192].decode("ascii") for i in range(0, len(text), 4192)]
    start = 95 * len(lines) // 100
    size = tokenizer.vocab_size()
    bos = tokenizer.bos_id()
    special = {bos, tokenizer.eos_id(), tokenizer.pad_id(), tokenizer.unk_id()}
    ordinary = sorted(set(range(size)) - special)
    rng = random.Random(20261119)

    counts = np.ones((size + 1, size + 1), dtype=np.float64)
    for line in lines[:240]:
        encoded = [bos, *tokenizer.encode(line), size]
        np.add.at(counts, (encoded[:-1], encoded[1:]), 1)
    np.save(out / "bigram.npy", np.log(counts / counts.sum(axis=1, keepdims=True)).astype("<f4"))

    cases, targets = [], []
    for i in range(18):
        chunk = start + i * (len(lines) - start) // 18
        ident = f"text8-{chunk}"
        target = [bos, *tokenizer.encode(lines[chunk])[64:191]]
        assert len(target) == 128
        position = 16 + (37 * i + 11) % 96
        operation = ("ins", "sub", "del")[i % 3]
        source = target.copy()
        if operation == "ins":
            source.pop(position)
        else:
            noise = rng.choice([token for token in ordinary if token not in target[position - 1:position + 2]])
            if operation == "sub":
                source[position] = noise
            else:
                source.insert(position, noise)
        assert target != source
        cases.append({"id": ident, "tokens": source})
        source_csv = ",".join(map(str, source))
        target_csv = ",".join(map(str, target))
        targets.append(f"{ident}\t{operation}\t{source_csv}\t{target_csv}\n")

    (out / "cases.jsonl").write_text("".join(json.dumps(row) + "\n" for row in cases))
    (out / "targets.tsv").write_text("".join(targets))
    (out / "fixture.json").write_text(json.dumps({
        "bytes": len(text), "text8_sha256": sha256(text).hexdigest(),
        "tokenizer_sha256": sha256(checkpoint["tokenizer"]).hexdigest(),
        "chunks": len(lines), "test_first_chunk_zero_based": start, "cases": len(cases),
    }, indent=2) + "\n")


if __name__ == "__main__":
    main(*map(Path, sys.argv[1:]))
