"""Verify the two published JiT modules and make their five allocations CPU-compatible."""
import argparse
import hashlib
from pathlib import Path
import urllib.request

GIT = "cbc743a2ada5e9762697da2c83f8c4f8379e8c17"
SOURCES = {"model_jit.py": "0293a23c01312317701c96704b85e7fe00b15d9261aa845731ea434103fd7563",
           "util/model_util.py": "f4f35cc86a41b374d9e3654c8a2cddc12fbb11d41a28d24f05cf667c008b912e"}
CHECKPOINT = "4ebcf24698748548d13bef1b4c3b26c72c6ec2bc633002b3f558697920cb2695"

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("archive", type=Path)
args = parser.parse_args()
for name, digest in SOURCES.items():
    path = args.archive / "src" / name
    if not path.is_file():
        path.parent.mkdir(parents=True, exist_ok=True)
        with urllib.request.urlopen(f"https://raw.githubusercontent.com/LTH14/JiT/{GIT}/{name}", timeout=40) as response:
            data = response.read()
    else:
        data = path.read_bytes()
    if hashlib.sha256(data).hexdigest() != digest:
        raise ValueError(f"unexpected published module bytes for {name}")
    if not path.exists():
        path.write_bytes(data)
    source = data.decode()
    if name == "model_jit.py":
        source = source.replace("dtype=query.dtype).cuda()", "dtype=query.dtype, device=query.device)")
    else:
        source = source.replace(".cuda()", "")
    if ".cuda()" in source:
        raise ValueError("unmapped device-specific allocation")
    out = args.archive / "src_cpu" / name
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(source)

with (args.archive / "assets/jit-b-16.pth").open("rb") as stream:
    if hashlib.file_digest(stream, "sha256").hexdigest() != CHECKPOINT:
        raise ValueError("unexpected JiT-B/16 checkpoint")
