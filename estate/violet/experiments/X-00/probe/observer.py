"""Serve fresh physical GPU memory observations from outside the capped worker."""

import argparse
import os
import socket
import stat
import subprocess
import time
from pathlib import Path


def device_query(uuid):
    query = "uuid,pci.bus_id,driver_version,memory.free,memory.total"
    proc = subprocess.run(
        ["/usr/bin/nvidia-smi", "-i", uuid, f"--query-gpu={query}", "--format=csv,noheader,nounits"],
        capture_output=True, text=True, timeout=5, check=True,
    )
    fields = [value.strip() for value in proc.stdout.strip().split(",")]
    if len(fields) != 5 or proc.stderr or not fields[3].isdigit() or not fields[4].isdigit():
        raise ValueError("invalid physical memory query")
    return fields


def observe(uuid, bdf):
    fields = device_query(uuid)
    if fields[0] != uuid or fields[1].lower() != bdf.lower():
        raise ValueError("physical GPU identity mismatch")
    group = next(line[3:] for line in Path("/proc/self/cgroup").read_text().splitlines()
                 if line.startswith("0::/"))
    return ",".join([*fields, str(int(time.time())), group]).encode() + b"\n"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("socket", type=Path)
    parser.add_argument("uuid")
    parser.add_argument("bdf")
    args = parser.parse_args()
    # Bind exclusively with mode 0600. The parent should use a private directory.
    os.umask(0o177)
    with socket.socket(socket.AF_UNIX) as server:
        server.bind(str(args.socket))
        identity = args.socket.lstat()
        try:
            server.listen(2)
            while True:
                client, _ = server.accept()
                with client:
                    client.settimeout(5)
                    client.sendall(observe(args.uuid, args.bdf))
        finally:
            current = args.socket.lstat()
            if stat.S_ISSOCK(current.st_mode) and current.st_ino == identity.st_ino:
                args.socket.unlink()


if __name__ == "__main__":
    main()
