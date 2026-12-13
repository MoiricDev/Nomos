"""Separate three visible observations and actions from the future frame."""
import argparse
import base64
import json
from pathlib import Path

import lance
import numpy as np

from project_text import write

STRIDE = 5
WINDOW = 20
NUM_EPISODES = 16


def actions_array(data):
    raw = data.combine_chunks().flatten()
    return raw.to_numpy(zero_copy_only=False).reshape(-1, 2)


def jpeg(value):
    if not value.startswith(b"\xff\xd8"):
        raise ValueError("expected the published Lance JPEG encoding")
    return base64.b64encode(value).decode("ascii")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("cases", type=Path)
    parser.add_argument("target_images", type=Path)
    args = parser.parse_args()
    data = lance.dataset(str(args.source))
    first = data.head(4096, columns=["episode_idx", "step_idx"])
    start_rows = np.flatnonzero(first["step_idx"].to_numpy() == 0)[:NUM_EPISODES]
    if len(start_rows) != NUM_EPISODES:
        raise ValueError("expected 16 episode starts")
    # The training and replay code fit scalar action statistics over the full table.
    action_data = actions_array(data.to_table(columns=["action"])["action"])
    clean = action_data[np.isfinite(action_data).all(axis=1)]
    mean = clean.mean(axis=0, dtype=np.float64)
    std = clean.std(axis=0, dtype=np.float64, ddof=1)
    print(json.dumps({"rows": len(action_data), "finite_rows": len(clean), "mean": mean.tolist(),
                      "std_ddof_1": std.tolist()}), flush=True)

    cases, targets = [], []
    for start in map(int, start_rows):
        episode = first["episode_idx"][start].as_py()
        rows = data.take(list(range(start, start + WINDOW)), columns=["episode_idx", "step_idx", "pixels"])
        if rows["episode_idx"].to_pylist() != [episode] * WINDOW:
            raise ValueError(f"clip crosses an episode boundary: {episode}")
        if rows["step_idx"].to_pylist() != list(range(WINDOW)):
            raise ValueError(f"unexpected clip steps: {episode}")
        frames = [jpeg(rows["pixels"][i].as_py()) for i in range(0, WINDOW, STRIDE)]
        normalized = (action_data[start:start + 3 * STRIDE] - mean) / std
        if not np.isfinite(normalized).all():
            raise ValueError(f"non-finite action in episode {episode}")
        key = f"pusht-episode-{episode:05d}-step-000"
        cases.append({"id": key, "case": {"kind": "pusht_next_embedding", "history": frames[:3],
                                         "actions": normalized.reshape(3, 2 * STRIDE).tolist()}})
        targets.append({"id": key, "case": {"kind": "pusht_target_image", "image": frames[3]}})
    write(args.cases, cases)
    write(args.target_images, targets)


if __name__ == "__main__":
    main()
