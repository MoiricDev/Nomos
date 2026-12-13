#!/usr/bin/env python3
"""Create two deterministic, author-made synthetic vision fixtures (stdlib only)."""

from __future__ import annotations

import argparse
import math
import struct
import zlib
from pathlib import Path


WIDTH = 256
HEIGHT = 192
BACKGROUND = (248, 249, 250)


def png_chunk(kind: bytes, payload: bytes) -> bytes:
    body = kind + payload
    return struct.pack(">I", len(payload)) + body + struct.pack(">I", zlib.crc32(body) & 0xFFFFFFFF)


def save_png(path: Path, pixels: list[list[tuple[int, int, int]]]) -> None:
    raw = b"".join(b"\x00" + bytes(channel for pixel in row for channel in pixel) for row in pixels)
    header = struct.pack(">IIBBBBB", WIDTH, HEIGHT, 8, 2, 0, 0, 0)
    payload = b"\x89PNG\r\n\x1a\n" + png_chunk(b"IHDR", header) + png_chunk(b"IDAT", zlib.compress(raw, 9)) + png_chunk(b"IEND", b"")
    path.write_bytes(payload)


def blank() -> list[list[tuple[int, int, int]]]:
    return [[BACKGROUND for _ in range(WIDTH)] for _ in range(HEIGHT)]


def circle(pixels: list[list[tuple[int, int, int]]], cx: int, cy: int, radius: int, color: tuple[int, int, int]) -> None:
    for y in range(max(0, cy - radius), min(HEIGHT, cy + radius + 1)):
        for x in range(max(0, cx - radius), min(WIDTH, cx + radius + 1)):
            if (x - cx) ** 2 + (y - cy) ** 2 <= radius**2:
                pixels[y][x] = color


def rectangle(pixels: list[list[tuple[int, int, int]]], x0: int, y0: int, x1: int, y1: int, color: tuple[int, int, int]) -> None:
    for y in range(y0, y1):
        for x in range(x0, x1):
            pixels[y][x] = color


def triangle(pixels: list[list[tuple[int, int, int]]], color: tuple[int, int, int]) -> None:
    # Integer scanline triangle with a horizontal base.
    for y in range(42, 151):
        half = (y - 42) * 0.53
        left, right = round(112 - half), round(112 + half)
        for x in range(max(0, left), min(WIDTH, right + 1)):
            pixels[y][x] = color


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("output_dir", type=Path)
    args = parser.parse_args()
    args.output_dir.mkdir(parents=True, exist_ok=True)

    image = blank()
    circle(image, 67, 97, 43, (246, 198, 37))  # yellow circle
    rectangle(image, 150, 54, 232, 136, (48, 112, 214))  # blue square
    save_png(args.output_dir / "yellow-circle-blue-square.png", image)

    image = blank()
    triangle(image, (42, 166, 93))  # green triangle; deliberately no red triangle
    circle(image, 194, 105, 38, (235, 130, 55))  # orange circle
    save_png(args.output_dir / "green-triangle-orange-circle.png", image)


if __name__ == "__main__":
    main()
