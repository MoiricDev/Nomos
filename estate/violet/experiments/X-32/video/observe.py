#!/usr/bin/env python3
"""Project one frozen X-32 film and use the X-31 CPU perception path."""

import argparse
from importlib.util import module_from_spec, spec_from_file_location
from os import link
from pathlib import Path
from shutil import copytree
import sys

HERE = Path(__file__).resolve().parent
EXPERIMENTS = HERE.parents[1]
sys.path.insert(0, str(EXPERIMENTS / "X-30/media"))

import inference
import media


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source_dir", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("scratch", type=Path)
    parser.add_argument("--projection-only", action="store_true")
    parser.add_argument("--cutoff-ms", type=int)
    args = parser.parse_args()
    manifest_path = args.source_dir / "source.json"
    manifest, source = media.source_manifest(manifest_path, intake=True)
    config = media.read_json(HERE / "sources.json")["films"][manifest["id"]]
    if (manifest["media_sha256"], manifest["source_url"], media.probe(source)[1]) != (
        config["media_sha256"], config["source_url"], config["duration_ms"]
    ):
        raise ValueError("source differs from the frozen X-32 edition")
    media.verify(args.source_dir / "captions.en.vtt", config["captions_sha256"])
    if args.cutoff_ms is not None and not 0 < args.cutoff_ms <= config["duration_ms"]:
        raise ValueError("semantic cutoff falls outside the frozen film")
    spec = spec_from_file_location("x31_trim_projection", EXPERIMENTS / "X-31/publisher/trim-projection.py")
    trim = module_from_spec(spec)
    spec.loader.exec_module(trim)
    media.read_frames = trim.read_frames
    args.output.mkdir(mode=0o700)
    projection = args.output / "projection" if args.projection_only else args.scratch / "projection"
    full = media.stage(manifest_path, projection, intake=True)
    selected = [row for row in full["windows"] if args.cutoff_ms is None or row["start_ms"] < args.cutoff_ms]
    through = selected[-1]["end_ms"]
    observation_projection = projection
    if len(selected) != len(full["windows"]) and not args.projection_only:
        observation_projection = args.scratch / "semantic-prefix"
        observation_projection.mkdir(mode=0o700)
        for row in selected:
            copytree(projection / row["id"], observation_projection / row["id"], copy_function=link)
        scoped = {**full, "duration_ms": through, "windows": selected}
        media.seal(observation_projection / "manifest.json", media.wire(scoped))

    media.seal(args.output / "source.json", manifest_path.read_bytes())
    media.seal(args.output / "full-projection.json", (projection / "manifest.json").read_bytes())
    media.seal(args.output / "projection.json", (observation_projection / "manifest.json").read_bytes())
    if not args.projection_only:
        observed = inference.observations(observation_projection, args.output / "native", anchors=[])
        counts = observed["counts"]
        complete = (counts["windows"] == counts["projected"] == counts["vision_windows"] == len(selected)
                    and counts["speech_chunks"] == counts["expected_speech_chunks"])
        media.seal(args.output / "coverage.json", media.wire({
            "source_id": manifest["id"], "full_duration_ms": config["duration_ms"],
            "full_projection_windows": len(full["windows"]), "requested_cutoff_ms": args.cutoff_ms,
            "semantically_observed_until_ms": through, "counts": counts, "complete_for_prefix": complete,
        }))
        if not complete:
            raise ValueError("incomplete SONAR or SmolVLM coverage within the frozen prefix")


if __name__ == "__main__":
    main()
