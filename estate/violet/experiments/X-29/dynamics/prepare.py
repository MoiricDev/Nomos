"""Write candidate projections and separate grading keys from public data."""

import json
from pathlib import Path
import re
import sys
import zipfile

import numpy as np
from PIL import Image
import pyarrow.parquet as pq
from tokenizers import Tokenizer


MOVES = ((-1, 0), (1, 0), (0, -1), (0, 1))


def write(path, records):
    with path.open("x") as stream:
        json.dump(records, stream, separators=(",", ":"))
        stream.write("\n")


def prepare_maze(assets, output):
    candidate = output / "ctm"
    candidate.mkdir()
    keys = []
    with zipfile.ZipFile(assets / "ctm-mazes.zip") as archive:
        selected = sorted(name for name in archive.namelist()
                          if re.fullmatch(r"mazes 2/large/test/0/[^/]+\.png", name))[:8]
        for case, filename in enumerate(selected):
            with archive.open(filename) as stream, Image.open(stream) as image:
                pixels = np.array(image.convert("RGB"), dtype=np.uint8)
            assert pixels.shape == (39, 39, 3), (filename, pixels.shape)
            blue = (pixels == [0, 0, 255]).all(axis=-1)
            start, = np.argwhere((pixels == [255, 0, 0]).all(axis=-1))
            goal, = np.argwhere((pixels == [0, 255, 0]).all(axis=-1))
            row, col = map(int, start)
            target = tuple(map(int, goal))
            remaining = {tuple(map(int, cell)) for cell in np.argwhere(blue)}
            route = []
            while (row, col) != target:
                steps = [(i, (row + dr, col + dc)) for i, (dr, dc) in enumerate(MOVES)]
                moves = [(i, point) for i, point in steps if point in remaining or point == target]
                assert len(moves) == 1, (filename, row, col, moves)
                action, (row, col) = moves[0]
                route.append(action)
                if (row, col) != target:
                    remaining.remove((row, col))
            assert not remaining, (filename, len(route), remaining)
            keys.append({"id": case, "source": filename,
                         "route": (route + [4] * 100)[:100]})
            pixels[blue] = 255
            Image.fromarray(pixels).save(candidate / f"{case}.png")
    assert len(keys) == 8
    write(output / "ctm-key.json", keys)


def prepare_text(assets, output, arm, encode):
    rows = pq.read_table(assets / "rwkv/wiki-test.parquet", columns=["text"])["text"]
    title_pattern = re.compile(r"^\s*=\s+[^=\s].*?[^=\s]\s+=\s*$")
    records = []
    keys = []
    used_titles = set()
    title = None
    for row, value in enumerate(rows):
        text = value.as_py()
        if title_pattern.fullmatch(text):
            title = text.strip()
            continue
        if title is None or title in used_titles:
            continue
        ids = encode(text)
        if len(ids) < 97:
            continue
        identifier = len(records)
        keys.append({"id": identifier, "row": row, "title": title, "target": ids[96]})
        records.append({"id": identifier, "tokens": ids[:96]})
        used_titles.add(title)
        if len(records) == 8:
            break
    assert len(records) == 8
    write(output / f"{arm}-input.json", records)
    write(output / f"{arm}-key.json", keys)


def prepare_mamba_short(output):
    rows = json.loads((output / "mamba2-input.json").read_text())[:2]
    sources = json.loads((output / "mamba2-key.json").read_text())[:2]
    assert len(rows) == len(sources) == len({key["title"] for key in sources}) == 2
    write(output / "mamba2-short-input.json",
          [{"id": row["id"], "tokens": row["tokens"][:24]} for row in rows])
    write(output / "mamba2-short-key.json",
          [{**key, "target": row["tokens"][24]} for row, key in zip(rows, sources, strict=True)])


def main():
    if len(sys.argv) == 3 and sys.argv[1] == "mamba2-short":
        prepare_mamba_short(Path(sys.argv[2]))
        return
    assets, output = map(Path, sys.argv[1:])
    sys.path.insert(0, str(assets / "rwkv7/runtime.whl"))
    from rwkv.rwkv_tokenizer import TRIE_TOKENIZER

    output.mkdir()
    prepare_maze(assets, output)
    for arm in ("rwkv", "mamba2", "xlstm"):
        tokenizer = Tokenizer.from_file(str(assets / arm / "tokenizer.json"))
        prepare_text(assets, output, arm, lambda text: tokenizer.encode(text, add_special_tokens=False).ids)
    tokenizer = TRIE_TOKENIZER(str(assets / "rwkv7/vocab.txt"))
    prepare_text(assets, output, "rwkv7", tokenizer.encode)
    write(output / "cfc-input.json", [1, 1.125, 1.25, 1.5, 2, 3, 4, 8])


if __name__ == "__main__":
    main()
