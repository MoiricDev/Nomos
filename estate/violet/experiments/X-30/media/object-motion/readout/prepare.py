"""Project previous sealed tracks and a separate source-geometry control."""

import argparse
from hashlib import sha256
import json
from pathlib import Path
from secrets import token_hex


PANELS = (
    (
        "learned", "learned", 18,
        "0a50f16d9c22a6e500e92eff2b14d6f3d6c0e0c607e476ca595cab598de69dd2",
        "d86e8bdcebc718cbd72580b204b04893fc60208d1c1da2e3e51ea84f917abd02",
    ),
    (
        "named", "reference_track", 12,
        "5d7cac9278691b8aa2392a79a6c74dacc93758642460602a6384cccc8ee453bf",
        "daa619db4b6759397780a08cb30961c7017c6a2d2efd6bad79ac3dcf12e95b60",
    ),
)


def load(path, expected):
    content = path.read_bytes()
    if sha256(content).hexdigest() != expected:
        raise ValueError(f"unexpected sealed content for {path}")
    return json.loads(content)


def emit(path, contents):
    with path.open("x", encoding="utf-8") as destination:
        json.dump(contents, destination, sort_keys=True, indent=2)
        destination.write("\n")


def prepare(previous, output):
    rows = []
    crosswalk = []
    seen_sources = set()
    for panel, arm, size, proposals_sha, roster_sha in PANELS:
        root = previous[panel]
        roster = load(root / "scorer/cohort.json", roster_sha)
        proposals = load(root / "proposals.json", proposals_sha)
        by_id = {row["id"]: row for row in roster}
        assert len(roster) == len(by_id) == size
        assert proposals["key_sha256"] == roster_sha
        sources = {row["source_id"] for row in roster}
        assert len(sources) == size and seen_sources.isdisjoint(sources)
        seen_sources.update(sources)
        joined = set()
        for proposal in proposals["proposals"]:
            if proposal["arm"] != arm:
                continue
            binding = proposal["binding"]
            local = binding["id"]
            mode = binding["mode"]
            assert mode in {"forward", "reverse"} and (local, mode) not in joined
            joined.add((local, mode))
            reference = by_id[local]
            assert binding["source_id"] == reference["source_id"]
            assert binding["source_sha256"] == reference["source_sha256"]
            released = reference["boxes_ppm"]
            if mode == "reverse":
                released = released[::-1]
            assert len(proposal["track"]) == len(released) == 4
            for kind, track in (("sam", proposal["track"]), ("released", released)):
                alias = token_hex(12)
                centers = [None if box is None else box[1] + box[3] for box in track]
                rows.append({"id": alias, "centers_y2": centers})
                crosswalk.append({
                    "id": alias, "panel": panel, "case_id": local,
                    "orientation": mode, "source": kind,
                })
        assert len(joined) == size * 2
    assert len(rows) == len(crosswalk) == len({row["id"] for row in rows}) == 120
    rows.sort(key=lambda row: row["id"])
    crosswalk.sort(key=lambda row: row["id"])
    (output / "input").mkdir(mode=0o700)
    (output / "output").mkdir(mode=0o700)
    emit(output / "input/tracks.json", {"schema": "violet-motion-readout-input-v1", "rows": rows})
    emit(output / "row-map.json", {"schema": "violet-motion-readout-map-v1", "rows": crosswalk})


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("learned", type=Path)
    parser.add_argument("named", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    prepare({"learned": args.learned, "named": args.named}, args.output)
