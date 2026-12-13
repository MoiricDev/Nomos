#!/usr/bin/env python3
"""Build the public projection and stage the existing, frozen XSum adapter for this cohort."""
import json
from hashlib import sha256
from pathlib import Path
import re
import subprocess
import sys

from transformers import AutoTokenizer

ROOT = Path("/data/violet/public-models")
OLD = ROOT / "module-survey-01"
ATLAS = ROOT / "capability-atlas-01"
ARCHIVE = ATLAS / "provider"
TOKENIZER = ROOT / "baselines/gpt2/607a30d783dfa663caf39e06633721c8d4cfcd7e"
LANE = Path("experiments/capability-atlas/provider")
SOURCE_ARTICLES = ATLAS / "ncm/panels/cases/xsum.jsonl"
NATIVE_TRACE = ATLAS / "ncm/xsum-02/native.trace.jsonl"
HISTORICAL = OLD / "public/xsum-16-prefix512.jsonl"
FILES = {
    SOURCE_ARTICLES: "b875c601d3de206791789d2136d1cfe64301ca785f4e904315eb0049dbc34d8d",
    NATIVE_TRACE: "08464759e804b74c7f983a0ab4eab9854c663cf4ec050f554a12c8614f8639e4",
    HISTORICAL: "1bc346b6a1f7d6265bcac516c286a14c8e2a4b6458e4d220f93d738e75f37d69",
    TOKENIZER / "tokenizer.json": "8414cab924d8b9b33013f0d221c5862f365ee9be39c5c2bfae8a5a9e970478a6",
}


def digest(data):
    return sha256(data).hexdigest()


def rows(data):
    return [json.loads(line) for line in data.splitlines()]


def record(name, data):
    path = ARCHIVE / name
    with path.open("xb") as output:
        output.write(data)
    path.chmod(0o400)


def replace_once(source, old, new):
    if source.count(old) != 1:
        raise ValueError(f"unexpected adapter source: expected exactly one {old!r}")
    return source.replace(old, new)


def lead(text):
    return re.split(r"(?<=[.!?])\s+", text.strip(), maxsplit=1)[0]


def main():
    revision, = sys.argv[1:]
    if not re.fullmatch("[0-9a-f]{40}", revision):
        raise ValueError("invalid source revision")
    frozen = subprocess.check_output(["git", "show", f"{revision}:{LANE}/protocol.md"])
    if (LANE / "protocol.md").read_bytes() != frozen:
        raise ValueError("protocol differs from frozen source")
    data = {path: path.read_bytes() for path in FILES}
    for path, expected in FILES.items():
        if digest(data[path]) != expected:
            raise ValueError(f"changed input: {path}")

    articles, trace = rows(data[SOURCE_ARTICLES]), rows(data[NATIVE_TRACE])
    ids = [row["id"] for row in articles]
    old_ids = [row["id"] for row in rows(data[HISTORICAL])]
    if len(set(ids)) != len(ids) or len(ids) != 8 or set(ids) & set(old_ids) or len(set(old_ids)) != 16:
        raise ValueError("cohort size, uniqueness or historical disjointness failed")
    tokenizer = AutoTokenizer.from_pretrained(str(TOKENIZER), local_files_only=True)
    projected, provenance = [], []
    for article, native in zip(articles, trace, strict=True):
        if article["id"] != native["id"] or article["case"]["kind"] != "article":
            raise ValueError("native trace and public articles differ in order or type")
        source = article["case"]["text"]
        source_ids = tokenizer.encode(source, add_special_tokens=False, verbose=False)
        prefix = source_ids[:512]
        if (native["source_tokens"] != len(source_ids)
                or native["prefix_ids"] != prefix + [50257] * (512 - len(prefix))):
            raise ValueError(f"native prefix mismatch for {native['id']}")
        visible = tokenizer.decode(prefix, clean_up_tokenization_spaces=False)
        if tokenizer.encode(visible, add_special_tokens=False) != prefix:
            raise ValueError(f"lossy visible-prefix projection for {native['id']}")
        if lead(source) != lead(visible):
            raise ValueError(f"the lead changes at prefix truncation for {native['id']}")
        projected.append({"id": native["id"], "case": {"kind": "article", "text": visible}})
        provenance.append({"id": native["id"], "visible_tokens": len(prefix), "source_tokens": len(source_ids),
                           "visible_text_sha256": digest(visible.encode()), "lead_equal_to_full_source": True})

    projection = "".join(json.dumps(row, ensure_ascii=False, separators=(",", ":")) + "\n"
                         for row in projected).encode()
    record("public-xsum.jsonl", projection)
    record("projection.json", (json.dumps({"projection_sha256": digest(projection), "cases": provenance,
                                           "input_sha256": {str(path): value for path, value in FILES.items()}},
                                          indent=2, sort_keys=True) + "\n").encode())
    record("protocol.md", frozen)

    paths = ["experiments/composite/providers", "experiments/X-16/src/case.rs", str(LANE),
             "experiments/intelligence-modules/evaluation/score_xsum.py", "workflow/run-cpu", "workflow/policy.json"]
    record("source.tar", subprocess.check_output(["git", "archive", "--format=tar", revision, *paths]))
    source_root = ARCHIVE / "source"
    source_root.mkdir(mode=0o700)
    subprocess.run(["tar", "-xf", str(ARCHIVE / "source.tar"), "-C", str(source_root)], check=True)
    xsum = source_root / "experiments/composite/providers/src/xsum.rs"
    if digest(xsum.read_bytes()) != "bfd8d4bcc3d585652ce19ac64e5a56b5712fdf0cfe4672771c0fb25f63f15bd2":
        raise ValueError("unexpected historical XSum adapter")
    source = xsum.read_text()
    for old, new in [
        (str(OLD / "provider"), str(ARCHIVE)),
        ('const STAGE: &str = "x26-xsum";', 'const STAGE: &str = "atlas-xsum";'),
        ("const CASES: usize = 16;", "const CASES: usize = 8;"),
        ("pinned 16-row input", "pinned eight-row input"),
        (FILES[HISTORICAL], digest(projection)),
        ("30c43073a95255e9f2cbc4db2b6d875ed65a5c52", revision),
        ("2442252d6ebe844e947b8a4e2cd1ada762f22e3a6dae44ecb0b31865b6eed7cc", digest(frozen)),
        ("violet/x26-luna-xsum-behavior/v1", "violet/atlas-luna-xsum-behavior/v1"),
        ("violet/x26-luna-xsum-result/v1", "violet/atlas-luna-xsum-result/v1"),
    ]:
        source = replace_once(source, old, new)
    xsum.write_text(source)
    record("staged-adapter.json", (json.dumps({
        "source_revision": revision, "source_archive_sha256": digest((ARCHIVE / "source.tar").read_bytes()),
        "adapted_xsum_sha256": digest(xsum.read_bytes()),
    }, indent=2, sort_keys=True) + "\n").encode())


if __name__ == "__main__":
    main()
