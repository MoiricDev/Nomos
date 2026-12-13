"""Build deterministic T5-style span corruptions of the eight registered C4 rows."""
import gzip
import hashlib
import json
import sys
from pathlib import Path

import numpy as np
from tokenizers import Tokenizer

root = Path(sys.argv[1])
switch = root / "weights/switch"
dense = root / "weights/dense"
assert (switch / "spiece.model").read_bytes() == (dense / "spiece.model").read_bytes()
tokenizer = Tokenizer.from_file(str(switch / "tokenizer.json"))
eos = tokenizer.token_to_id("</s>")
prefix = tokenizer.token_to_id("<pad>")


def segment_lengths(length, count, rng):
    cuts = sorted(rng.choice(np.arange(1, length), count - 1, replace=False))
    return [int(right-left) for left, right in zip([0, *cuts], [*cuts, length])]


requests, answers = [], []
with gzip.open(root / "source/prefix.gz", "rt") as data:
    for row, line in enumerate(data):
        text = json.loads(line)["text"]
        tokens = tokenizer.encode(text, add_special_tokens=False).ids[:128]
        if len(tokens) != 128:
            continue
        rng = np.random.default_rng(29112026 + row)
        plain = segment_lengths(109, 6, rng)
        masked = segment_lengths(19, 6, rng)
        offset, visible, target = 0, [], []
        for i, (keep, drop) in enumerate(zip(plain, masked)):
            sentinel = tokenizer.token_to_id(f"<extra_id_{i}>")
            assert sentinel is not None
            visible.extend(tokens[offset:offset + keep])
            offset += keep
            visible.append(sentinel)
            target.extend([sentinel, *tokens[offset:offset + drop]])
            offset += drop
        target.append(eos)
        visible.append(eos)
        assert offset == 128 and len(visible) == 116 and len(target) == 26
        requests.append(dict(row=row, input_ids=visible, decoder_input_ids=[prefix, *target[:-1]]))
        answers.append(dict(row=row, source_sha256=hashlib.sha256(text.encode()).hexdigest(), target=target))
        if len(answers) == 8:
            break
assert len(answers) == 8
(root / "inputs/requests.json").write_text(json.dumps(requests))
(root / "source/targets.json").write_text(json.dumps(answers))
