"""Read the GPU limit of the current Violet worker without allocating device memory."""
import argparse
from datetime import datetime, timezone
import json
from pathlib import Path
import re
import subprocess


def query(args):
    result = subprocess.run(["nvidia-smi", *args], capture_output=True, text=True, timeout=15)
    # The model and driver suffice for this experiment; omit the device serial identity.
    output = re.sub(r"GPU-[0-9a-fA-F-]{36}", "<device-id>", result.stdout + result.stderr)
    return {"command": result.args, "exit": result.returncode, "reply": output.strip()}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path, help="fresh result file inside the run directory")
    args = parser.parse_args()
    group = next(line[3:] for line in Path("/proc/self/cgroup").read_text().splitlines()
                 if line.startswith("0::/"))
    leaf = Path("/sys/fs/cgroup") / group.lstrip("/")
    if leaf.name != "violet-research.service":
        parser.error("launch with workflow/run-cpu so the readback is for the research worker")
    gpu = query(["-i", "0", "--query-gpu=name,driver_version,memory.total", "--format=csv,noheader"])
    limit = query(["memory-limits", "--get", "-i", "0", "--namespace", str(leaf)])
    result = dict(as_of=datetime.now(timezone.utc).isoformat(timespec="seconds"), worker=group,
                  gpu=gpu, limit=limit, controller_files={n: (leaf / n).exists() for n in ("dmem.max", "misc.max")},
                  allocation_trials=0, gate="unqualified",
                  scope="Read-only inventory. Qualifying an allocation path requires a separate controlled trial.")
    with args.output.open("x") as out:
        json.dump(result, out, indent=2)
        out.write("\n")


if __name__ == "__main__":
    main()
