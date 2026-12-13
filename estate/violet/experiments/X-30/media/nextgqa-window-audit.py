#!/usr/bin/env python3
"""Measure localization limits of fixed observation windows on official validation labels."""

import argparse
from collections import Counter
import csv
from decimal import Decimal
from fractions import Fraction
from hashlib import sha256
from io import StringIO
import json
from pathlib import Path


INPUTS = {
    "questions": "ac5a1eb1d6dee9cd84ab7f9c94ab345b2404646f24b79ac182cd2aa9e2d424c1",
    "locations": "4feb23e53102cb2d4779e857ff8f9fd9b552fc38435621406b2ed9b0bf76204b",
}
GRID_MS = (1000, 2000, 4000, 5000, 8000, 16000, 30000)
SCHEDULES = {f"{width // 1000}s_grid": ((width, width),) for width in GRID_MS}
SCHEDULES.update({"8s_half_stride": ((8000, 4000),),
                  "16s_half_stride": ((16000, 8000),),
                  "4s_16s_grids": ((4000, 4000), (16000, 16000))})
FOUR_WINDOWS = {
    "quarters": ((0, 20), (20, 40), (40, 60), (60, 80)),
    "overlapping_fifths": ((0, 32), (16, 48), (32, 64), (48, 80)),
    "centered_eighths": ((5, 15), (25, 35), (45, 55), (65, 75)),
    "centered_seven_fortieths": ((3, 17), (23, 37), (43, 57), (63, 77)),
    "halves_and_quarters": ((0, 40), (10, 30), (40, 80), (50, 70)),
    "halves_and_eighths": ((0, 40), (15, 25), (40, 80), (55, 65)),
}
FOUR_DOMAIN = b"violet-nextgqa-four-contact-validation-v1\0"
EXISTING_CLIPS = {"6413546609", "11871253306", "3562017845"}


def milliseconds(seconds):
    converted = seconds * 1000
    if converted != int(converted):
        raise ValueError("Annotation time cannot be represented in integer milliseconds")
    return int(converted)


def pairs(duration, schedule):
    return sorted({(start, min(duration, start + width))
                   for width, hop in schedule for start in range(0, duration, hop)})


def hits(window, reference):
    start, end = window
    iop = iou = False
    for left, right in reference:
        overlap = max(0, min(end, right) - max(start, left))
        iop |= 2 * overlap >= end - start
        iou |= 2 * overlap >= (end - start) + (right - left) - overlap
    return iop, iou


def trusted(path, role):
    data = path.read_bytes()
    if sha256(data).hexdigest() != INPUTS[role]:
        raise ValueError(f"Unexpected official validation {role} bytes")
    return data


def roster(questions, locations):
    cases = {}
    rejected = 0
    seen = set()
    for question in csv.DictReader(StringIO(questions.decode("utf-8"))):
        video_id, question_id = question["video_id"], question["qid"]
        video = locations[video_id]
        identity = (video_id, question_id)
        if identity in seen:
            raise ValueError("Duplicate benchmark question")
        seen.add(identity)
        duration = milliseconds(video["duration"])
        reference = [tuple(map(milliseconds, pair)) for pair in video["location"][question_id]]
        unique_choice = sum(question["answer"] == question[f"a{i}"] for i in range(5)) == 1
        if unique_choice and reference and all(0 <= left < right <= duration for left, right in reference):
            cases.setdefault(video_id, (duration, []))[1].append(reference)
        else:
            rejected += 1
    labeled = {(video, qid) for video, item in locations.items() for qid in item["location"]}
    if len(seen) != 3358 or seen != labeled or rejected != 3 or len(cases) != 567:
        raise ValueError("Validation roster does not match independently verified coverage")
    return cases, rejected


def evaluate(cases, schedule, *, relative=False):
    counts = Counter()
    expected = {"iop": Fraction(), "iou": Fraction()}
    for duration, questions in cases.values():
        if relative:
            windows = [(lo * duration // 80, hi * duration // 80) for lo, hi in schedule]
        else:
            windows = pairs(duration, schedule) if schedule else [(0, duration)]
        count = len(windows)
        counts["windows"] += count
        for reference in questions:
            iop, iou = map(sum, zip(*(hits(window, reference) for window in windows), strict=True))
            counts["any_iop"] += bool(iop)
            counts["any_iou"] += bool(iou)
            expected["iop"] += Fraction(iop, count)
            expected["iou"] += Fraction(iou, count)
    return {**counts, "uniform_window_expected_hits":
            {name: [value.numerator, value.denominator] for name, value in expected.items()}}


def four_contact(cases):
    groups = {"calibration": {}, "audit": {}}
    for video, (duration, questions) in cases.items():
        if video not in EXISTING_CLIPS and 32000 <= duration <= 58000:
            bucket = "calibration" if sha256(FOUR_DOMAIN + video.encode()).digest()[0] < 192 else "audit"
            groups[bucket][video] = duration, questions
    report = {}
    for bucket, videos in groups.items():
        report[bucket] = {"videos": len(videos), "eligible": sum(len(rows) for _, rows in videos.values()),
                          "schedules": {name: evaluate(videos, windows, relative=True)
                                        for name, windows in FOUR_WINDOWS.items()}}
    calibration = report["calibration"]["schedules"]
    selected = min(calibration, key=lambda name:
                   (-calibration[name]["any_iou"], -calibration[name]["any_iop"], name))
    return {"schema": "violet-nextgqa-four-contact-window-audit-v1", "input_sha256": INPUTS,
            "study_clip_exclusions": sorted(EXISTING_CLIPS), "eligible_clock_range_ms": [32000, 58000],
            "hash_split": "SHA-256 of domain, NUL, and ASCII video id. First byte <192 calibrates.",
            "relative_intervals_in_eightieths": FOUR_WINDOWS,
            "calibration_choice": selected, "selection": "max any_iou, then any_iop, then name",
            "partitions": report}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("questions", type=Path)
    parser.add_argument("locations", type=Path)
    parser.add_argument("result", type=Path)
    parser.add_argument("--four-contact", action="store_true")
    args = parser.parse_args()
    questions = trusted(args.questions, "questions")
    locations = json.loads(trusted(args.locations, "locations"), parse_float=Decimal)
    cases, rejected = roster(questions, locations)
    schedules = {"full_video": (), **SCHEDULES}
    result = {"schema": "violet-nextgqa-validation-window-audit-v1",
              "input_sha256": INPUTS, "videos": len(cases),
              "eligible": sum(len(questions) for _, questions in cases.values()),
              "excluded": rejected,
              "schedules": {name: {"width_and_stride_ms": schedule, **evaluate(cases, schedule)}
                            for name, schedule in schedules.items()}}
    if (result["schedules"]["full_video"]["any_iop"],
            result["schedules"]["full_video"]["any_iou"]) != (356, 356):
        raise ValueError("Whole-video check differs from independent native overlap audit")
    if args.four_contact:
        result = four_contact(cases)
    with args.result.open("x") as stream:
        json.dump(result, stream, indent=2, sort_keys=True)
        stream.write("\n")
    if args.four_contact:
        print(f"Calibrated {len(FOUR_WINDOWS)} four-contact schedules. Selected {result['calibration_choice']}.")
    else:
        print(f"Audited {result['eligible']} validation questions on {len(schedules)} schedules.")


if __name__ == "__main__":
    main()
