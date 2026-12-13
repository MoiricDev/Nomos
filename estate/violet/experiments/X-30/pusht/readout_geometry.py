"""Project pose and action features solely from the delivered PushT inputs."""

import base64
from io import BytesIO
import json
import sys

import numpy as np
from PIL import Image

COLORS = {"agent": (65, 105, 225), "block": (119, 136, 153)}
GRID = 112
WORLD = 512
BLOCK_WIDTH = 120


def decoded_image(encoded):
    with Image.open(BytesIO(base64.b64decode(encoded, validate=True))) as frame:
        if frame.size != (224, 224) or frame.mode != "RGB":
            raise ValueError("expected a 224×224 RGB scene")
        return np.array(frame)


def mask(frame, name):
    rgb = np.array(COLORS[name], dtype=float)
    light = np.floor(np.minimum(255, 1.2 * rgb))
    pixels = frame.astype(np.int16)
    return (np.abs(pixels - rgb).max(axis=2) <= 18) | (np.abs(pixels - light).max(axis=2) <= 18)


def coordinates(selected):
    xy = np.argwhere(selected)[:, ::-1]
    if len(xy) < 40:
        raise ValueError("object mask too small")
    return (xy + 0.5) * (WORLD / selected.shape[0])


def start_features(frame):
    block = coordinates(mask(frame, "block"))
    pusher = coordinates(mask(frame, "agent")).mean(axis=0)
    center = block.mean(axis=0)
    centered = block - center
    _, axes = np.linalg.eigh(centered.T @ centered)
    stem = axes[:, -1]
    if np.mean((centered @ stem) ** 3) < 0:
        stem = -stem
    sin, cos = -stem[0], stem[1]
    to_local = np.array([[cos, sin], [-sin, cos]])
    return center, cos, sin, to_local, to_local @ (pusher - center) / BLOCK_WIDTH


def rows(stream, normalization):
    mean = np.asarray(normalization["action_mean"])
    scale = np.asarray(normalization["action_std_ddof_1"])
    seen = set()
    for line in stream:
        case = json.loads(line)
        id = case["id"]
        if not isinstance(id, str) or not id or id in seen or any(c.isspace() for c in id):
            raise ValueError("invalid scene identity")
        seen.add(id)
        frame = decoded_image(case["history"][-1])
        center, cos, sin, to_local, pusher = start_features(frame)
        plans = np.asarray(case["plans"])
        if plans.shape != (4, 8, 10) or not np.isfinite(plans).all():
            raise ValueError("invalid action bank")
        raw = plans.reshape(4, 2, 20, 2) * scale + mean
        halves = raw.mean(axis=2) @ to_local.T
        goal = mask(decoded_image(case["goal"]), "block")[1::2, 1::2]
        if goal.shape != (GRID, GRID) or int(goal.sum()) < 100:
            raise ValueError("invalid goal silhouette")
        packed = np.packbits(goal.reshape(-1), bitorder="big").tobytes().hex()
        yield [id, *center, cos, sin, *pusher, *halves.flatten(), packed]


def main():
    with open("/normalization.json") as src:
        normalization = json.load(src)["pusht_normalization"]
    for row in rows(sys.stdin, normalization):
        print(*row, sep="\t")


if __name__ == "__main__":
    main()
