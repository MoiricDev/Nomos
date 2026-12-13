"""Project eight fixed public references into matched noisy latent inputs."""

import json
from pathlib import Path
import sys

from spacy.lang.en import English
import torch

from denoising import TIMESTEP, diffusion


def main():
    assets, output = map(Path, sys.argv[1:])
    output.mkdir()
    vocab = json.loads((assets / "vocab.json").read_text())
    assert len(vocab) == 821 and [vocab[name] for name in ("START", "END", "UNK", "PAD")] == list(range(4))
    records = []
    visited = set()
    tokenizer = English().tokenizer
    for row, line in enumerate((assets / "src1_test.txt").read_text().splitlines()):
        attributes, reference = line.split("||", 1)
        name = attributes.split("|", 1)[0].removeprefix("name :").strip()
        if name in visited:
            continue
        words = [token.text for token in tokenizer(reference) if not token.is_space]
        if not 8 <= len(words) <= 40 or any(word not in vocab for word in words):
            continue
        records.append({"row": row, "restaurant": name, "tokens": [vocab[word] for word in words]})
        visited.add(name)
        if len(records) == 8:
            break
    assert len(records) == len(visited) == 8
    tokens = torch.tensor([([0] + record["tokens"] + [1] + [3] * 64)[:64]
                           for record in records], dtype=torch.long)
    weights = torch.load(assets / "ema_0.9999_200000.pt", map_location="cpu", weights_only=True, mmap=True)
    table = weights["word_embedding.weight"]
    assert table.shape == (821, 16) and torch.isfinite(table).all()
    clean = table[tokens].float()
    noise = torch.randn(clean.shape, generator=torch.Generator().manual_seed(0))
    corrupted = diffusion(spaced=False).q_sample(clean, torch.full((8,), TIMESTEP), noise=noise)
    assert corrupted.shape == (8, 64, 16) and torch.isfinite(corrupted).all()
    torch.save(corrupted, output / "input.pt")
    (output / "key.json").write_text(json.dumps(records, sort_keys=True) + "\n")


if __name__ == "__main__":
    main()
