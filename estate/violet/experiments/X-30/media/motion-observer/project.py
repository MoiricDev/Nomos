"""Prepare matched video requests and retain the source clock outside inference."""
from argparse import ArgumentParser
from hashlib import sha256
from importlib import import_module
from pathlib import Path
import re
import subprocess
import sys
from time import monotonic

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE.parents[2] / "X-31/publisher"))

from media import HEIGHT, WIDTH, digest, input_path, read_json, seal, verify, wire

read_frames = import_module("trim-projection").read_frames
FRAME_COUNT = 8
ORDERED = list(range(FRAME_COUNT))
INTERIOR_REVERSED = [0, *range(6, 0, -1), 7]
SOURCE = re.compile(r"[0-9]{1,14}")
HEX = re.compile(r"[0-9a-f]{64}")
RELEASED = {"6413546609", "11871253306", "3562017845"}


def require(valid, message):
    if not valid:
        raise ValueError(message)


def prompts(question):
    labels = [f"{label}. {choice}" for label, choice in zip("ABCDE", question["choices"], strict=True)]
    presented = question["question"] + "\n" + "\n".join(labels)
    answer = ("Answer the question using evidence you can see in the clip. "
              "Choose one answer letter. Choose F if the available evidence is insufficient.\n"
              + presented + "\nF. Insufficient visual evidence")
    locator = ("Does this clip contain enough directly visible evidence to decide between the "
               "listed answers? Judge only what is shown, including any required actions and "
               "their order. Choose A for yes or B for no.\n" + presented)
    blind = ("Answer from the wording alone. Choose one answer letter. "
             "Choose F if the evidence is insufficient.\n"
             + presented + "\nF. Insufficient evidence")
    return answer, locator, blind


class Projection:
    def __init__(self, output):
        self.output = output
        self.candidate = output / "input"
        self.candidate.mkdir(mode=0o700, parents=True)
        self.clips = []
        self.requests = []

    def clip(self, frames, width, height, **provenance):
        name = f"c{len(self.clips):04d}"
        pixels = b"".join(frames)
        require(len(pixels) == FRAME_COUNT * width * height * 3, "invalid packed RGB sample extent")
        seal(self.candidate / f"{name}.rgb", pixels)
        record = {"id": name, "width": width, "height": height, "frames": FRAME_COUNT,
                  "sha256": sha256(pixels).hexdigest()}
        self.clips.append((record, provenance))
        return name

    def request(self, clip, permutation, prompt, legal, **provenance):
        require(0 < len(prompt.encode()) <= 1800, "visual prompt exceeds byte budget")
        request = {"clip": clip, "permutation": permutation, "prompt": prompt, "legal": legal}
        self.requests.append((request, provenance))

    def finish(self, schema, source_commitment, elapsed):
        self.requests.sort(key=lambda pair: sha256(b"violet-motion-request-v1\0" + wire(pair)).digest())
        candidate, plan = [], []
        for index, (request, provenance) in enumerate(self.requests):
            name = f"r{index:04d}"
            candidate.append({"id": name, **request})
            plan.append({"id": name, "clip": request["clip"], **provenance})
        path = self.candidate / "requests.json"
        seal(path, wire({"schema": "violet-nextgqa-motion-requests-v1",
                         "clips": [row for row, _ in self.clips], "requests": candidate}))
        report = {"schema": schema, "source_commitment_sha256": source_commitment,
                  "candidate_sha256": digest(path), "clips": [
                      {"id": row["id"], **meta} for row, meta in self.clips],
                  "requests": plan, "projection_seconds": elapsed,
                  "decoder": subprocess.check_output(["ffmpeg", "-version"], text=True).splitlines()[0]}
        seal(self.output / "plan.json", wire(report))
        return {"candidate_sha256": report["candidate_sha256"], "plan_sha256": digest(self.output / "plan.json"),
                "clips": len(self.clips), "requests": len(plan)}


def stage(cohort, expected, output):
    start = monotonic()
    verify(cohort, expected)
    data = read_json(cohort)
    require(set(data) == {"schema", "sources"} and data["schema"] == "violet-x30-motion-cohort-v1"
            and len(data["sources"]) == 3, "invalid cohort")
    projection = Projection(output)
    sources, cases = set(), set()
    for source in data["sources"]:
        source_id = source["source_id"]
        clock = source["clock_ms"]
        require(set(source) == {"source_id", "clock_ms", "media_file", "media_sha256", "questions"}
                and SOURCE.fullmatch(source_id) and source_id not in sources | RELEASED
                and type(clock) is int and 32_000 <= clock <= 58_000
                and source["media_file"] == f"{source_id}.mp4"
                and HEX.fullmatch(source["media_sha256"]) and len(source["questions"]) == 2, "invalid source")
        sources.add(source_id)
        path = input_path(cohort.parent / "media", source["media_file"])
        verify(path, source["media_sha256"])
        require(path.stat().st_size <= 16 * 1024 * 1024, "source exceeds recorded budget")
        clips = []
        for quarter in range(4):
            lo, hi = quarter * clock // 4, (quarter + 1) * clock // 4
            frames = read_frames(path, lo, hi, output)
            target = [lo + (hi - lo) * (2 * index + 1) // 16 for index in ORDERED]
            selected = [min(frames, key=lambda row: abs(row[0] - stamp)) for stamp in target]
            stamps = [stamp for stamp, _ in selected]
            require(len(set(stamps)) == FRAME_COUNT, "eight distinct sample times are required")
            clips.append(projection.clip([rgb for _, rgb in selected], WIDTH, HEIGHT,
                                         source_id=source_id, source_sha256=source["media_sha256"],
                                         quarter=quarter, interval_ms=[lo, hi], sample_ms=stamps))
        verify(path, source["media_sha256"])
        for question in source["questions"]:
            case = question["id"]
            require(set(question) == {"id", "choices", "question"} and HEX.fullmatch(case) and case not in cases
                    and question["question"].strip() and len(question["choices"]) == 5
                    and all(choice.strip() for choice in question["choices"]), "invalid question")
            cases.add(case)
            answer, locator, blind = prompts(question)
            projection.request(None, None, blind, "ABCDEF", case_id=case, mode="text_only", task="answer")
            for clip in clips:
                for mode, order in (("ordered", ORDERED), ("interior_reversed", INTERIOR_REVERSED)):
                    projection.request(clip, order, answer, "ABCDEF", case_id=case, mode=mode, task="answer")
                    projection.request(clip, order, locator, "AB", case_id=case, mode=mode, task="locate")
    return projection.finish("violet-nextgqa-motion-plan-v1", expected, monotonic() - start)


def probe(previous, expected, output):
    start = monotonic()
    commitment = previous / "projection.json"
    verify(commitment, expected)
    original = read_json(commitment)
    keys = previous / "scorer/keys.json"
    verify(keys, original["key_sha256"])
    sys.path.insert(0, str(HERE.parents[2] / "X-29/video-control"))
    decode = import_module("stage").decode
    projection = Projection(output)
    labels = read_json(keys)
    prompt = ("In this short video, in which direction does the person move the main object? "
              "Choose one letter.\nA. Down\nB. Up\nC. No clear direction\nD. Left\nE. Right\n"
              "F. Insufficient visual evidence")
    for label in (43, 45):
        name = next(row["id"] for row in labels if row["label"] == label)
        record = next(row for row in original["sources"] if row["id"] == name)
        video = previous / "originals" / f"{name}.webm"
        verify(video, record["video_sha256"])
        width, height, _, samples, raw = decode(video)
        require(samples == record["sample_indices"] and sha256(raw).hexdigest() == record["rgb_sha256"],
                "previous native samples did not reproduce")
        stride = width * height * 3
        chosen = [index * 15 // 7 for index in ORDERED]
        view = [raw[index * stride:(index + 1) * stride] for index in chosen]
        clip = projection.clip(view, width, height, source_id=name, source_sha256=record["video_sha256"],
                               decoded_frame_indices=[samples[index] for index in chosen])
        reference = "AB" if label == 43 else "BA"
        for index, (mode, order) in enumerate((("ordered", ORDERED), ("reverse", list(reversed(ORDERED))))):
            projection.request(clip, order, prompt, "ABCDEF", case_id=clip, mode=mode, task="answer",
                               reference=reference[index])
    projection.request(None, None, prompt, "ABCDEF", case_id="text-probe", mode="text_only", task="answer")
    return projection.finish("violet-ssv2-motion-observer-probe-v1", expected, monotonic() - start)


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("stage", "probe"))
    parser.add_argument("source", type=Path)
    parser.add_argument("sha256")
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    require(not args.output.exists(), "use a fresh projection directory")
    result = (stage if args.mode == "stage" else probe)(args.source, args.sha256, args.output)
    print(wire(result).decode(), end="")


if __name__ == "__main__":
    main()
