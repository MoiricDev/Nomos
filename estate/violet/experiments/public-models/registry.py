#!/usr/bin/env python3
"""Import pinned public checkpoints and create independent editable variants."""
import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
from tempfile import TemporaryDirectory
from urllib.parse import quote

CATALOG = Path(__file__).with_name("catalog.json")
DEFAULT_ROOT = Path("/data/violet/public-models")


def file_hashes(path, spec):
    if path.is_symlink() or not path.is_file() or path.stat().st_size != spec["bytes"]:
        raise ValueError(f"Missing file or incorrect byte size: {path}")
    sha = hashlib.sha256()
    git = hashlib.sha1(f"blob {spec['bytes']}\0".encode()) if "git_blob" in spec else None
    with path.open("rb") as handle:
        while block := handle.read(1024 * 1024):
            sha.update(block)
            if git is not None:
                git.update(block)
    if git is not None and git.hexdigest() != spec["git_blob"]:
        raise ValueError(f"Git blob mismatch: {path}")
    digest = sha.hexdigest()
    if "sha256" in spec and digest != spec["sha256"]:
        raise ValueError(f"SHA-256 mismatch: {path}")
    return digest


def baseline(root, bundle):
    return root / "baselines" / bundle["id"] / bundle["revision"]


def verify(directory, bundle):
    hashes = {f["path"]: file_hashes(directory / f["path"], f) for f in bundle["files"]}
    files = {p.relative_to(directory).as_posix() for p in directory.rglob("*") if p.is_file() or p.is_symlink()}
    if files != set(hashes) | {"violet-import.json"}:
        raise ValueError(f"Unexpected baseline inventory: {directory}")
    if json.loads((directory / "violet-import.json").read_text()) != provenance(bundle, hashes):
        raise ValueError(f"Baseline provenance mismatch: {directory}")
    return hashes


def provenance(bundle, hashes):
    return {"repository": bundle["repository"], "revision": bundle["revision"],
            "license": bundle["license"], "implementation": bundle["implementation"], "sha256": hashes}


def fetch(bundle, spec, destination, cache):
    relative = spec["path"]
    candidate = cache / relative if cache else None
    if candidate and candidate.is_file():
        subprocess.run(["cp", "--reflink=auto", "--", candidate, destination], check=True)
    else:
        project = bundle["repository"]
        revision = bundle["revision"]
        host = (f"https://huggingface.co/{project}/resolve/{revision}" if bundle["source"] == "hf"
                else f"https://raw.githubusercontent.com/{project}/{revision}")
        subprocess.run(["curl", "--fail", "--location", "--silent", "--show-error", "--retry", "3",
                        "--connect-timeout", "20", "--speed-limit", "1024", "--speed-time", "90",
                        "--output", destination, f"{host}/{quote(relative)}"], check=True)
    return file_hashes(destination, spec)


def save_json(path, record):
    path.write_text(json.dumps(record, indent=2, sort_keys=True) + "\n")


def acquire(root, bundle, cache):
    target = baseline(root, bundle)
    target.parent.mkdir(parents=True, exist_ok=True)
    if target.exists():
        verify(target, bundle)
        return
    # Keep verified partial progress across interrupted acquisitions. Publish the entire
    # directory only after all files match upstream, under the registry lock.
    stage = target.with_name("." + target.name + ".staging")
    stage.mkdir(exist_ok=True)
    hashes = {}
    for spec in bundle["files"]:
        dest = stage / spec["path"]
        dest.parent.mkdir(parents=True, exist_ok=True)
        if dest.exists():
            digest = file_hashes(dest, spec)
        else:
            with TemporaryDirectory(dir=dest.parent) as tmp:
                pending = Path(tmp) / "download"
                digest = fetch(bundle, spec, pending, cache)
                pending.chmod(0o444)
                pending.replace(dest)
        hashes[spec["path"]] = digest
    manifest = stage / "violet-import.json"
    save_json(manifest, provenance(bundle, hashes))
    manifest.chmod(0o444)
    stage.rename(target)
    for path, _, _ in os.walk(target, topdown=False):
        Path(path).chmod(0o555)


def fork(root, bundle, name):
    if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_.-]{0,95}", name):
        raise ValueError("Use a short alphanumeric variant name with optional dots, dashes or underscores.")
    source = baseline(root, bundle)
    hashes = verify(source, bundle)
    parent = root / "variants" / bundle["id"]
    parent.mkdir(parents=True, exist_ok=True)
    target = parent / name
    if target.exists():
        raise FileExistsError(target)
    with TemporaryDirectory(dir=parent) as tmp:
        stage = Path(tmp) / "variant"
        stage.mkdir()
        for spec in bundle["files"]:
            rel = spec["path"]
            dst = stage / rel
            dst.parent.mkdir(parents=True, exist_ok=True)
            subprocess.run(["cp", "--reflink=auto", "--", source / rel, dst], check=True)
            dst.chmod(0o644)
            if dst.samefile(source / rel) or file_hashes(dst, spec) != hashes[rel]:
                raise ValueError(f"Variant copy is not independent and identical: {dst}")
        save_json(stage / "violet-parent.json", {"id": bundle["id"], "revision": bundle["revision"],
                                                  "sha256": hashes})
        stage.rename(target)
    return target


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=DEFAULT_ROOT)
    sub = parser.add_subparsers(dest="action", required=True)
    import_cmd = sub.add_parser("import")
    import_cmd.add_argument("ids", nargs="*")
    import_cmd.add_argument("--opendcoder-cache", type=Path)
    sub.add_parser("verify").add_argument("ids", nargs="*")
    variant = sub.add_parser("fork")
    variant.add_argument("id")
    variant.add_argument("name")
    args = parser.parse_args()
    bundles = {b["id"]: b for b in json.loads(CATALOG.read_text())["bundles"]}
    ids = [args.id] if args.action == "fork" else args.ids or list(bundles)
    if missing := set(ids) - bundles.keys():
        parser.error(f"Unknown model IDs: {sorted(missing)}")
    args.root.mkdir(parents=True, exist_ok=True)
    with (args.root / ".registry.lock").open("a") as handle:
        fcntl.flock(handle, fcntl.LOCK_EX)
        for key in ids:
            b = bundles[key]
            if args.action == "import":
                acquire(args.root, b, args.opendcoder_cache if key == "opendcoder" else None)
            elif args.action == "verify":
                verify(baseline(args.root, b), b)
            else:
                print(fork(args.root, b, args.name))
            print(f"{args.action} {key} {b['revision'][:12]}", flush=True)


if __name__ == "__main__":
    main()
