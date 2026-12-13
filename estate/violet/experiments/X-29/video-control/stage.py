"""Freeze original SSv2 validation clips and an answer-free decoded projection."""

from argparse import ArgumentParser
from hashlib import file_digest, sha1, sha256
import json
from pathlib import Path
import subprocess
import tarfile


REVISION = "bc4a6e2b1c32e0b3608baf1d1a837b582f0057a8"
PART = "20bn-something-something-v2-00"
PART_SHA256 = "df05cdf88f3c6801ee2afcaa0869996eba86aa7b432633bc98d442d69fc18a0a"
FRAME_COUNT = 16
CLIP_COUNT = 4


def json_file(path, obj):
    with path.open("x") as stream:
        json.dump(obj, stream, indent=2)
        stream.write("\n")


def digest(path):
    with path.open("rb") as stream:
        return file_digest(stream, "sha256").hexdigest()


def decode(path):
    probe = subprocess.check_output([
        "/usr/bin/ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries",
        "stream=width,height,codec_name", "-of", "json", str(path),
    ], timeout=15)
    stream, = json.loads(probe)["streams"]
    width, height = stream["width"], stream["height"]
    if stream["codec_name"] != "vp9" or not (0 < width <= 640 and 0 < height <= 480):
        raise ValueError("unexpected original SSv2 video format")
    frames = subprocess.check_output([
        "/usr/bin/ffmpeg", "-nostdin", "-v", "error", "-threads", "1", "-i", str(path),
        "-map", "0:v:0", "-an", "-sn", "-frames:v", "160", "-threads", "1",
        "-fps_mode", "passthrough", "-pix_fmt", "rgb24", "-f", "rawvideo", "-",
    ], timeout=15)
    extent = width * height * 3
    count, remainder = divmod(len(frames), extent)
    if remainder or count >= 160:
        raise ValueError("unexpected raw video frame extent")
    if count < FRAME_COUNT:
        return None
    samples = [index * (count - 1) // (FRAME_COUNT - 1) for index in range(FRAME_COUNT)]
    selected = b"".join(frames[idx * extent:(idx + 1) * extent] for idx in samples)
    return width, height, count, samples, selected


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("bundle", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    dataset = args.bundle / "dataset"
    config = json.loads((args.bundle / "model/config.json").read_bytes())
    registry = json.loads((dataset / "registry.json").read_bytes())
    if registry["sha"] != REVISION:
        raise ValueError("unexpected public dataset mirror revision")
    files = {row["rfilename"]: row for row in registry["siblings"]}
    part = dataset / PART
    if digest(part) != PART_SHA256 or files[f"videos/{PART}"]["lfs"]["sha256"] != PART_SHA256:
        raise ValueError("SSv2 archive part differs from its pinned registry")
    annotations = {}
    for name in ("validation.json", "train.json", "labels.json"):
        data = (dataset / name).read_bytes()
        git_blob = sha1(f"blob {len(data)}\0".encode() + data).hexdigest()
        row = files[name]
        actual = sha256(data).hexdigest() if "lfs" in row else git_blob
        expected = row["lfs"]["sha256"] if "lfs" in row else row["blobId"]
        if actual != expected:
            raise ValueError(f"annotation differs from registry: {name}")
        annotations[name] = json.loads(data)
    validation = {row["id"]: row for row in annotations["validation.json"]}
    train = {row["id"] for row in annotations["train.json"]}
    label_to_index = annotations["labels.json"]
    labels = {index: name.replace("[", "").replace("]", "") for index, name in config["id2label"].items()}
    if {name: index for index, name in labels.items()} != label_to_index:
        raise ValueError("published checkpoint class order differs from SSv2 labels")
    output = args.output
    output.mkdir(mode=0o700)
    visible = output / "input"
    visible.mkdir()
    originals = output / "originals"
    originals.mkdir()
    candidate = []
    targets = []
    used_labels = set()
    with tarfile.open(part, "r|gz") as videos:
        for member in videos:
            path = Path(member.name)
            source_id = path.stem
            if not member.isfile() or path.suffix != ".webm" or source_id not in validation or source_id in train:
                continue
            target = validation[source_id]
            template = target["template"].replace("[", "").replace("]", "")
            if template in used_labels:
                continue
            if not 0 < member.size <= 8 * 1024 * 1024:
                raise ValueError("unexpected video archive member size")
            with videos.extractfile(member) as stream:
                original = stream.read()
            clip_id = f"clip-{len(candidate):02}"
            path = originals / f"{clip_id}.webm"
            path.write_bytes(original)
            info = decode(path)
            if info is None:
                path.unlink()
                continue
            width, height, count, samples, selected = info
            row = {
                "id": clip_id,
                "width": width,
                "height": height,
                "frames": FRAME_COUNT,
                "rgb_sha256": sha256(selected).hexdigest(),
            }
            candidate.append(row)
            (visible / f"{clip_id}.rgb").write_bytes(selected)
            targets.append({
                "id": clip_id,
                "label": int(label_to_index[template]),
                "source_id": source_id,
                "template": target["template"],
                "video_sha256": sha256(original).hexdigest(),
                "video_bytes": len(original),
                "decoded_frames": count,
                "sample_indices": samples,
            })
            used_labels.add(template)
            if len(candidate) == CLIP_COUNT:
                break
    if len(candidate) != CLIP_COUNT:
        raise ValueError("source archive prefix did not yield the required validation clips")
    json_file(visible / "clips.json", candidate)
    json_file(output / "keys.json", targets)
    json_file(output / "projection.json", {
        "source_revision": REVISION,
        "archive_part_sha256": PART_SHA256,
        "validation_sha256": digest(dataset / "validation.json"),
        "train_sha256": digest(dataset / "train.json"),
        "labels_sha256": digest(dataset / "labels.json"),
        "decoder": subprocess.check_output(["/usr/bin/ffmpeg", "-version"], text=True, timeout=5).splitlines()[0],
        "candidate_sha256": digest(visible / "clips.json"),
        "key_sha256": digest(output / "keys.json"),
    })


if __name__ == "__main__":
    main()
