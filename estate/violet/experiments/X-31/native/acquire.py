#!/usr/bin/env python3
"""Retrieve only the official ZIP64 directory and the frozen validation members."""

import argparse
from concurrent.futures import ThreadPoolExecutor
from hashlib import sha256
from http.client import HTTPException
import io
import json
import os
from pathlib import Path, PurePosixPath
import re
import time
from urllib.error import URLError
from urllib.request import HTTPRedirectHandler, Request, build_opener
import zipfile

from roster import N_DEV, N_HELD, encode


URL = "https://storage.googleapis.com/dm-perception-test/zip_data/valid_videos.zip"
GENERATION = "1685479088600941"
ETAG = '"-CO3u6PLynf8CEAE="'
ARCHIVE_SIZE = 75_375_143_328
MAX_READ = 128 * 1024 * 1024
MAX_TOTAL = 2 * 1024**3
T = 60


class NoRedirect(HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None


class RangeArchive:
    """Provide the subset of binary seek/read used by ZipFile and record wire ranges."""

    def __init__(self, index=None):
        self.position = 0
        self.index = {} if index is None else index
        self.record_index = index is None
        self.requests = []
        self.opener = build_opener(NoRedirect())

    def seekable(self):
        return True

    def tell(self):
        return self.position

    def seek(self, offset, whence=io.SEEK_SET):
        start = {io.SEEK_SET: 0, io.SEEK_CUR: self.position, io.SEEK_END: ARCHIVE_SIZE}[whence]
        if not 0 <= start + offset <= ARCHIVE_SIZE:
            raise OSError("ZIP64 seek outside pinned archive")
        self.position = start + offset
        return self.position

    def read(self, amount=-1):
        first = self.position
        size = ARCHIVE_SIZE - first if amount < 0 else min(amount, ARCHIVE_SIZE - first)
        if size == 0:
            return b""
        if not 0 < size <= MAX_READ:
            raise ValueError("ZIP64 read exceeds its range bound")
        cached = self.index.get((first, size))
        if cached is not None:
            self.position += size
            return cached
        last = first + size - 1
        request = Request(f"{URL}?generation={GENERATION}", headers={
            "Range": f"bytes={first}-{last}", "Accept-Encoding": "identity", "If-Match": ETAG,
        })
        for attempt in range(3):
            row = {"first": first, "last": last}
            self.requests.append(row)
            try:
                with self.opener.open(request, timeout=T) as response:
                    headers = response.headers
                    if (response.status != 206 or headers.get("Content-Range") != f"bytes {first}-{last}/{ARCHIVE_SIZE}"
                            or headers.get("Content-Length") != str(size) or headers.get("ETag") != ETAG
                            or headers.get("X-Goog-Generation") != GENERATION
                            or headers.get("Content-Encoding", "identity") != "identity"):
                        raise ValueError("HTTP response differs from the pinned byte range or object identity")
                    data = response.read(size + 1)
                    row["bytes"] = len(data)
                    if len(data) != size:
                        raise OSError("truncated range")
                    self.position += size
                    if self.record_index:
                        self.index[first, size] = data
                    return data
            except (URLError, HTTPException, OSError) as error:
                row["error"] = str(error)[:500]
                if attempt == 2:
                    raise OSError(f"range {first}-{last} failed") from error
                time.sleep(1 << attempt)
            except ValueError as error:
                row["error"] = str(error)
                raise
        raise RuntimeError("unreachable bounded range retry")


def select(archive, public_rows):
    available = {}
    for member in archive.infolist():
        name = PurePosixPath(member.filename)
        if not re.fullmatch(r"video_\d+\.mp4", name.name):
            continue
        if name.stem in available:
            raise ValueError(f"duplicate archive member: {name.stem}")
        if name.is_absolute() or ".." in name.parts:
            raise ValueError("unsafe ZIP64 member name")
        available[name.stem] = member
    return [(row, available.get(row["source_id"])) for row in public_rows]


def extract(archive, remote, row, member, directory):
    source_id = row["source_id"]
    result = {"source_id": source_id, "split": row["split"], "requests": []}
    if member is None:
        return result | {"status": "unavailable", "reason": "missing_zip_member"}
    path = directory / f"{source_id}.mp4"
    result.update(member=member.filename, offset=member.header_offset, compressed_bytes=member.compress_size,
                  bytes=member.file_size, crc32=f"{member.CRC:08x}")
    before = len(remote.requests)
    try:
        if not (0 < member.file_size <= MAX_READ and 0 < member.compress_size <= MAX_READ
                and 0 <= member.header_offset < archive.start_dir):
            raise ValueError("ZIP64 member exceeds its byte bound")
        with archive.open(member) as stream:
            data = stream.read(member.file_size + 1)
        if len(data) != member.file_size:
            raise ValueError("ZIP member is truncated")
        with path.open("xb") as handle:
            handle.write(data)
        path.chmod(0o400)
        result.update(status="ready", sha256=sha256(data).hexdigest())
    except (ValueError, OSError, RuntimeError, zipfile.BadZipFile) as error:
        result.update(status="unavailable", reason=f"{type(error).__name__}: {error}")
    result["requests"] = remote.requests[before:]
    return result


def acquire(roster, directory, split, workers, retry_from):
    raw = roster.read_bytes()
    rows = json.loads(raw)["rows"]
    if len(rows) != N_DEV + N_HELD or len({row["source_id"] for row in rows}) != len(rows):
        raise ValueError("expected frozen 80-source roster")
    rows = [row for row in rows if row["split"] == split]
    if len(rows) != {"development": N_DEV, "held": N_HELD}[split]:
        raise ValueError("split is not the frozen size")
    if retry_from is not None:
        earlier = json.loads(retry_from.read_bytes())
        if (earlier["roster_sha256"] != sha256(raw).hexdigest()
                or [row["source_id"] for row in earlier["rows"]] != [row["source_id"] for row in rows]):
            raise ValueError("previous receipt does not match the frozen split")
        gaps = {row["source_id"] for row in earlier["rows"] if row["status"] == "unavailable"}
        rows = [row for row in rows if row["source_id"] in gaps]
        if not rows:
            raise ValueError("no failed sources to retry")
    if any(not re.fullmatch(r"video_\d+", row["source_id"]) for row in rows):
        raise ValueError("invalid source ID")
    directory.mkdir(mode=0o700)
    remote = RangeArchive()
    with zipfile.ZipFile(remote) as index:
        selected = select(index, rows)
        index_receipt = {"start": index.start_dir, "entries": len(index.infolist()), "requests": remote.requests}
        declared = sum(member.compress_size for _, member in selected if member is not None)
        if declared > MAX_TOTAL:
            raise ValueError("selected payload exceeds the aggregate download bound")
        metadata = {"url": URL, "generation": GENERATION, "etag": ETAG, "archive_bytes": ARCHIVE_SIZE,
                    "roster_sha256": sha256(raw).hexdigest(), "index": index_receipt}
        results = []
        with ThreadPoolExecutor(max_workers=workers) as pool:
            # ZipFile shares the seek position of its backing range stream. Clone its
            # immutable index for each batch, keeping a separate connection and cursor.
            def fetch_batch(batch):
                child = RangeArchive(remote.index)
                with zipfile.ZipFile(child) as fork:
                    return [extract(fork, child, row, member, directory) for row, member in batch]

            for batch in pool.map(fetch_batch, (selected[i::workers] for i in range(workers))):
                results.extend(batch)
        by_id = {row["source_id"]: row for row in results}
        return metadata | {"rows": [by_id[row["source_id"]] for row in rows]}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("roster", type=Path)
    parser.add_argument("directory", type=Path)
    parser.add_argument("split", choices=("development", "held"))
    parser.add_argument("--retry-from", type=Path)
    parser.add_argument("--workers", type=int, choices=range(1, 5), default=4)
    args = parser.parse_args()
    os.umask(0o077)
    receipt = acquire(args.roster, args.directory, args.split, args.workers, args.retry_from)
    with (args.directory / "acquisition.json").open("xb") as out:
        out.write(encode(receipt))
    (args.directory / "acquisition.json").chmod(0o400)
    print(json.dumps({"ready": sum(row["status"] == "ready" for row in receipt["rows"]),
                      "enrolled": len(receipt["rows"]), "receipt": str(args.directory / "acquisition.json")}))


if __name__ == "__main__":
    main()
