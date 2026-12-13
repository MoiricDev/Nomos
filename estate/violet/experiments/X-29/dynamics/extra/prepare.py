"""Freeze public G1 prefixes and deterministic scalar sLSTM gates."""

import json
from pathlib import Path
import re
import sys


def write(path, cases):
    with path.open("x") as stream:
        json.dump(cases, stream, separators=(",", ":"), sort_keys=True)
        stream.write("\n")


def prepare_slstm():
    cases = []
    for index in range(1, 9):
        sign = -1 if index % 2 else 1
        gates = [[(step - index / 2) * 0.5, (step % 3 - 1) * 1.5,
                  sign * (step + 1) / 2, sign / 3] for step in range(index)]
        cases.append({"id": index, "gates": gates + [[0.0, 0.0, 0.0, 0.0]]})
    return cases


def prepare_g1(assets):
    import pyarrow.parquet as pq
    from tokenizers import Tokenizer

    tokenizer = Tokenizer.from_file(str(assets / "rwkv-g1/model/tokenizer.json"))
    config = json.loads((assets / "rwkv-g1/model/config.json").read_text())
    assert config["eos_token_id"] == 0
    rows = pq.read_table(assets / "rwkv/wiki-test.parquet", columns=["text"])["text"]
    title_pattern = re.compile(r"^\s*=\s+[^=\s].*?[^=\s]\s+=\s*$")
    titles = set()
    title = None
    cases = []
    keys = []
    for index, row in enumerate(rows):
        text = row.as_py()
        if title_pattern.fullmatch(text):
            title = text.strip()
            continue
        if title is None or title in titles:
            continue
        tokens = tokenizer.encode(text, add_special_tokens=False).ids
        if len(tokens) < 33:
            continue
        identifier = len(cases)
        cases.append({"id": identifier, "tokens": tokens[:32]})
        keys.append({"id": identifier, "row": index, "title": title, "next": tokens[32]})
        titles.add(title)
        if len(cases) == 4:
            break
    assert len(titles) == 4
    return cases, keys


def main():
    arm, source, destination = sys.argv[1:]
    assets, output = Path(source), Path(destination)
    if arm == "slstm":
        write(output / "slstm.json", prepare_slstm())
    elif arm == "g1":
        cases, keys = prepare_g1(assets)
        write(output / "g1.json", cases)
        write(output / "g1-key.json", keys)
    else:
        raise ValueError(f"Unknown arm {arm}")


if __name__ == "__main__":
    main()
