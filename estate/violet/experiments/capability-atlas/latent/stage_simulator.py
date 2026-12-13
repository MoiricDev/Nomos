"""Project measured future images and states apart from simulator action cases."""
import argparse
import base64
from io import BytesIO
import json
from pathlib import Path

import numpy as np
from PIL import Image

from simulator import candidate_actions, load_push, replay
from stage import digest, write


def jpeg(frame):
    encoded = BytesIO()
    Image.fromarray(frame).save(encoded, format="JPEG", quality=95)
    return base64.b64encode(encoded.getvalue()).decode("ascii")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("archive", type=Path)
    args = parser.parse_args()
    archive = args.archive
    qualification = json.loads((archive / "replay-01.json").read_text())
    if [row["seed"] for row in qualification if row["exact_replay"] and row["shared_prefix"]] != [403998, 403999]:
        raise ValueError("simulator did not meet cold replay qualification")
    stats = json.loads((archive.parent / "inputs.json").read_text())["pusht_normalization"]
    center, std = np.array(stats["action_mean"]), np.array(stats["action_std_ddof_1"])
    factory = load_push(args.source)
    bank = candidate_actions()
    plans = ((bank - center) / std).reshape(len(bank), 2, 10).tolist()
    cases, images, states = [], [], []
    for seed in range(404000, 404016):
        branches = [replay(factory, seed, actions) for actions in bank]
        anchor, prefix = branches[0]
        for other, other_prefix in branches[1:]:
            if not np.array_equal(prefix, other_prefix) or not all(
                np.array_equal(a, b) for x, y in zip(anchor[:3], other[:3], strict=True)
                for a, b in zip(x, y, strict=True)
            ):
                raise ValueError(f"simulator histories differ before the branch on {seed}")
        key = f"pusht-sim-{seed}"
        past = ((np.tile(prefix, (10, 1)) - center) / std).reshape(2, 10).tolist()
        cases.append({"id": key, "history": [jpeg(frame) for frame, _ in anchor[:3]],
                      "past_actions": past, "plans": plans})
        images.append({"id": key, "targets": [[jpeg(frame) for frame, _ in branch[-2:]]
                                             for branch, _ in branches]})
        states.append({"id": key, "state_step10": anchor[2][1].tolist(),
                       "future_states": [[state.tolist() for _, state in branch[-2:]]
                                         for branch, _ in branches], "future_actions": bank.tolist()})
    for name, projection in (("cases", cases), ("images", images), ("states", states)):
        write(archive / f"simulator.{name}.jsonl", projection)
    fingerprints = {path.name: digest(path) for path in sorted(archive.glob("simulator.*.jsonl"))}
    with (archive / "inputs.json").open("x") as output:
        json.dump({"projections_sha256": fingerprints, "archive_sha256": digest(archive / "stable-worldmodel.tar.gz"),
                   "qualification_sha256": digest(archive / "replay-01.json")}, output, indent=2)
        output.write("\n")


if __name__ == "__main__":
    main()
