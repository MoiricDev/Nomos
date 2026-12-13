"""Check paired native evidence before inference without reading any answer key."""
import argparse
from collections import Counter
import json
from pathlib import Path
import struct

from run_lane import ARMS, decode, file_hash, request_id


def grid(value):
    if (type(value) is not list or not 1 <= len(value) <= 30
            or type(value[0]) is not list or not 1 <= len(value[0]) <= 30):
        raise ValueError("invalid grid shape")
    width = len(value[0])
    if any(type(row) is not list or len(row) != width
           or any(type(pixel) is not int or not 0 <= pixel <= 9 for pixel in row) for row in value):
        raise ValueError("invalid grid cells")
    return value


def arc(value, typed):
    def unwrap(value):
        if typed:
            if type(value) is not dict or set(value) != {"rows"}:
                raise ValueError("typed ARC grid needs exactly one rows field")
            return grid(value["rows"])
        return grid(value)

    train, test = ("demonstrations", "queries") if typed else ("train", "test")
    if type(value) is not dict or set(value) != {train, test}:
        raise ValueError("unexpected ARC evidence fields")
    if (type(value[train]) is not list or not 1 <= len(value[train]) <= 4
            or type(value[test]) is not list or len(value[test]) != 3):
        raise ValueError("unexpected ARC demonstration or query count")
    pairs = []
    for sample in value[train]:
        if type(sample) is not dict or set(sample) != {"input", "output"}:
            raise ValueError("unexpected ARC demonstration fields")
        pairs.append((unwrap(sample["input"]), unwrap(sample["output"])))
    return pairs, [unwrap(query) for query in value[test]]


def surface_text(value, typed):
    if not typed:
        if type(value) is not str or not value:
            raise ValueError("flat text evidence must be the original string")
        return value.split()
    if (type(value) is not dict or set(value) != {"tokens"} or type(value["tokens"]) is not list
            or not value["tokens"]
            or any(type(token) is not str or token.split() != [token] for token in value["tokens"])):
        raise ValueError("typed text evidence must be a non-empty list of original tokens")
    return value["tokens"]


def check(path, images=None):
    panels = {}
    for line in path.read_bytes().splitlines(keepends=True):
        if len(line) > 32768:
            raise ValueError("request exceeds the 32 KiB budget")
        request = decode(line)
        ident = request_id(request)
        case = request["case"]
        if set(case) != {"dataset", "arm", "evidence"}:
            raise ValueError("unexpected case fields")
        dataset, arm = case["dataset"], case["arm"]
        parse = {"conceptarc": arc, "cogs": surface_text, "cogent_raw_image": surface_text}.get(dataset)
        if parse is None or arm not in ARMS:
            raise ValueError("unexpected dataset or arm")
        arms = panels.setdefault((dataset, ident), {})
        if arm in arms:
            raise ValueError("duplicate paired arm")
        value = case["evidence"]
        arms[arm] = (parse(value, arm.startswith("structured")), value)
    for arms in panels.values():
        if set(arms) != set(ARMS):
            raise ValueError("incomplete paired case")
        if any(parsed != arms["flat_off"][0] for parsed, _ in arms.values()):
            raise ValueError("paired arms received different evidence")
        if (arms["flat_on"][1] != arms["flat_off"][1] or arms["general_control"][1] != arms["flat_off"][1]
                or arms["structured_on"][1] != arms["structured_off"][1]):
            raise ValueError("same-representation arms received different evidence")
    totals = Counter(dataset for dataset, _ in panels)
    if not totals:
        raise ValueError("empty paired frame")
    attachments = {}
    for dataset, ident in panels:
        if dataset != "cogent_raw_image":
            continue
        if images is None or not ident.isascii() or not ident.replace("-", "").replace("_", "").isalnum():
            raise ValueError("raw CoGenT needs an original PNG path per safe opaque ID")
        image = images / f"{ident}.png"
        if image.is_symlink() or not image.is_file():
            raise ValueError("raw CoGenT image is not a regular file")
        with image.open("rb") as stream:
            header = stream.read(24)
        if (len(header) != 24 or header[:8] != b"\x89PNG\r\n\x1a\n"
                or header[12:16] != b"IHDR" or struct.unpack(">II", header[16:24]) != (480, 320)):
            raise ValueError("raw CoGenT image does not have its original 480x320 PNG geometry")
        attachments[ident] = {"sha256": file_hash(image), "bytes": image.stat().st_size}
    return totals, attachments


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("requests", type=Path)
    parser.add_argument("--images", type=Path)
    parser.add_argument("--expected-image-sha256", type=Path)
    args = parser.parse_args()
    totals, attachments = check(args.requests, args.images)
    if args.expected_image_sha256:
        expected = json.loads(args.expected_image_sha256.read_text())
        if expected != {ident: value["sha256"] for ident, value in attachments.items()}:
            raise ValueError("native images do not match the custodian's pin")
    png_bytes = sum(item["bytes"] for item in attachments.values())
    print(json.dumps({"requests_sha256": file_hash(args.requests), "roots": totals,
                      "image_attachments": attachments, "png_bytes": png_bytes,
                      "png_bytes_across_arms": png_bytes * len(ARMS)}, sort_keys=True))
