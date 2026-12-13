"""Read the named ARC embedding shape from a bounded PyTorch release prefix."""

from argparse import ArgumentParser
from hashlib import sha256
import json
from pathlib import Path
import pickletools
import struct


def embedding(prefix):
    with prefix.open("rb") as source:
        data = source.read(16384)
    if data[:4] != b"PK\x03\x04" or struct.unpack_from("<H", data, 8)[0]:
        raise ValueError("expected an uncompressed ZIP local record")
    filename, extra = struct.unpack_from("<HH", data, 26)
    archive_entry = data[30:30 + filename].decode()
    if not archive_entry.endswith("/data.pkl"):
        raise ValueError("ZIP entry is not PyTorch data.pkl")
    ops = list(pickletools.genops(data[30 + filename + extra:]))
    names = [offset for offset, (_, arg, _) in enumerate(ops)
             if isinstance(arg, str) and arg.endswith(".puzzle_emb.weights")]
    if len(names) != 1:
        raise ValueError("expected one puzzle embedding")
    start = names[0]
    persistent = next(index for index in range(start, len(ops)) if ops[index][0].name == "BINPERSID")
    shape = [value for _, value, _ in ops[persistent + 2:persistent + 4]]
    if ops[persistent + 4][0].name != "TUPLE2" or shape[1] != 512:
        raise ValueError("unexpected embedding shape encoding")
    return {"checkpoint_zip_entry": archive_entry, "prefix_bytes": len(data),
            "prefix_sha256": sha256(data).hexdigest(), "tensor": ops[start][1],
            "shape": shape, "stored_elements": shape[0] * shape[1]}


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("hrm", type=Path)
    parser.add_argument("trm", type=Path)
    args = parser.parse_args()
    print(json.dumps({"hrm": embedding(args.hrm), "trm": embedding(args.trm)}, indent=2))
