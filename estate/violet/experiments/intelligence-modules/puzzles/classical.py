"""Run clue-only exact controls under the same worker and namespace policy."""
import argparse
from collections import deque
import json
from pathlib import Path
import subprocess
import sys


def shortest_path(puzzle):
    from maze_codec import neighbors

    start, end = puzzle["start"], puzzle["end"]
    previous = {start: None}
    frontier = deque([start])
    while frontier:
        cell = frontier.popleft()
        if cell == end:
            path = [end]
            while path[-1] != start:
                path.append(previous[path[-1]])
            return path[::-1]
        for adjacent in neighbors(cell, puzzle["height"], puzzle["width"]):
            if adjacent not in previous and not puzzle["walls"][adjacent]:
                previous[adjacent] = cell
                frontier.append(adjacent)
    raise ValueError("unreachable maze goal")


def solve_maze():
    for line in sys.stdin:
        row = json.loads(line)
        prediction = {"kind": "path_solution", "path": shortest_path(row["case"])}
        print(json.dumps({"id": row["id"], "prediction": prediction}, separators=(",", ":")))


def run_control(cases, out, binary):
    from run import HERE, LIBRARIES, PYTHON, LIMIT, limit_output, sha, write_frozen

    mounts = [(Path("/usr/lib64") / library, "/lib64/" + library) for library in LIBRARIES]
    argv = ["/usr/bin/bwrap", "--unshare-all", "--unshare-user", "--disable-userns", "--new-session",
            "--die-with-parent", "--clearenv", "--cap-drop", "ALL", "--setenv", "LANG", "C.UTF-8"]
    if binary:
        mounts.append((binary, "/solver/sudoku"))
        actual = ["/solver/sudoku"]
    else:
        mounts.extend(((PYTHON, "/python"), (HERE / "classical.py", "/solver/classical.py"),
                       (HERE / "maze_codec.py", "/solver/maze_codec.py")))
        actual = ["/python/bin/python3.12", "-B", "/solver/classical.py", "--maze"]
    for origin, target in mounts:
        argv.extend(("--ro-bind", str(origin), target))
    argv.extend(("--remount-ro", "/", "--chdir", "/", "--", *actual))
    content = cases.read_bytes()
    expected = [json.loads(line)["id"] for line in content.splitlines()]
    proc = subprocess.run(argv, input=content, env={}, timeout=240, preexec_fn=limit_output, capture_output=True)
    if proc.returncode or len(proc.stdout) > LIMIT:
        raise ValueError(f"control failed ({proc.returncode}): {proc.stderr[:4096]!r}")
    rows = [json.loads(line) for line in proc.stdout.splitlines()]
    if [row["id"] for row in rows] != expected:
        raise ValueError("control case coverage mismatch")
    predictions = [{"id": row["id"], "prediction": row["prediction"]} for row in rows]
    write_frozen(out, b"".join((json.dumps(row) + "\n").encode() for row in predictions))
    meta = {"inputs_sha256": sha(cases), "predictions_sha256": sha(out), "adapter_sha256": sha(Path(__file__))}
    if binary:
        meta["solver_binary_sha256"] = sha(binary)
        meta["metrics"] = [{key: value for key, value in row.items() if key != "prediction"} for row in rows]
    write_frozen(out.with_suffix(".control.json"), (json.dumps(meta, indent=2) + "\n").encode())


if __name__ == "__main__":
    if sys.argv[1:] == ["--maze"]:
        solve_maze()
    else:
        cli = argparse.ArgumentParser(description=__doc__)
        cli.add_argument("cases", type=Path)
        cli.add_argument("out", type=Path)
        cli.add_argument("--sudoku-binary", type=Path)
        args = cli.parse_args()
        run_control(args.cases, args.out, args.sudoku_binary)
