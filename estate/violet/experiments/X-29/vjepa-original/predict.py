"""Evaluate the original released V-JEPA ViT-L and SSv2 probe on one paired clip."""

from hashlib import sha256
import json
from pathlib import Path
import resource
from sys import argv, stderr
from time import monotonic_ns
from types import SimpleNamespace

from decord import VideoReader, cpu
import numpy as np
import torch
import torch.nn as nn

from evals.video_classification_frozen.utils import ClipAggregation, EvalVideoTransform
from src.datasets.video_dataset import VideoDataset
from src.models.attentive_pooler import AttentiveClassifier
from src.models.vision_transformer import vit_large


class SerialEncoder(nn.Module):
    """Keep the upstream six-view layout while bounding encoder working memory."""

    def __init__(self, encoder):
        super().__init__()
        self.encoder = encoder
        self.embed_dim = encoder.embed_dim
        self.num_heads = encoder.num_heads

    def forward(self, batch):
        return torch.cat([self.encoder(view) for view in batch.split(1)], dim=0)


def load_module(file, key, module):
    checkpoint = torch.load(file, map_location="cpu", mmap=True, weights_only=True)
    state = {}
    for name, tensor in checkpoint[key].items():
        parameter = name.removeprefix("module.").removeprefix("backbone.")
        if parameter in state:
            raise ValueError("duplicate publisher parameter after prefix normalization")
        state[parameter] = tensor
    module.load_state_dict(state, strict=True, assign=True)
    if any(p.device.type != "cpu" or p.dtype != torch.float32 for p in module.parameters()):
        raise ValueError("publisher parameters did not load exactly as CPU float32")
    return module.eval()


def tensor_sha(tensor):
    return sha256(tensor.contiguous().numpy().tobytes()).hexdigest()


def predict(aggregate, probe, transform, frames):
    segments = [[view.unsqueeze(0) for view in transform(clip)] for clip in frames]
    if any(len(segment) != 3 or any(list(view.shape) != [1, 3, 16, 224, 224]
                                   for view in segment) for segment in segments):
        raise ValueError("release transform produced an invalid shape")
    features = aggregate(segments)
    if len(features) != 3 or any(list(view.shape) != [1, 3136, 1024] for view in features):
        raise ValueError("release aggregation produced an invalid shape")
    per_view = [probe(view).softmax(dim=1) for view in features]
    scores = sum(per_view) / len(per_view)
    if list(scores.shape) != [1, 174] or not torch.isfinite(scores).all():
        raise ValueError("probe prediction is not a finite 174-class distribution")
    return {
        "pixel_shape": [2, 3, 1, 3, 16, 224, 224],
        "pixel_sha256": [tensor_sha(view) for segment in segments for view in segment],
        "feature_shape": [3, 1, 3136, 1024],
        "feature_sha256": [tensor_sha(view) for view in features],
        "probability_sha256": tensor_sha(scores),
        "predicted": scores.topk(5).indices[0].tolist(),
    }


def main():
    torch.set_num_threads(4)
    torch.set_num_interop_threads(1)
    clip_index = int(argv[1])
    row = json.loads(Path("/input/clips.json").read_bytes())[clip_index]
    clip = Path(f'/input/{row["id"]}.webm')
    source_sha = sha256(clip.read_bytes()).hexdigest()
    if source_sha != row["video_sha256"]:
        raise ValueError("original clip hash changed")
    native = SimpleNamespace(frames_per_clip=16, frame_step=4, num_clips=2, duration=None,
                             filter_long_videos=10**9, filter_short_videos=False,
                             allow_clip_overlap=True, random_clip_sampling=False)
    raw, indices = VideoDataset.loadvideo_decord(native, str(clip))
    reader = VideoReader(str(clip), num_threads=1, ctx=cpu(0))
    if len(reader) != row["decoded_frames"] or raw.shape != (32, row["height"], row["width"], 3):
        raise ValueError("source clip or release sampler extent changed")
    if any(np.any(np.diff(segment) < 0) for segment in indices):
        raise ValueError("native segment frames are not in chronological order")
    anchor = reader.get_batch([row["control_frame"]]).asnumpy()
    print(json.dumps({"source_sha256": source_sha, "decoded_frames": len(reader),
                      "stage": "native_frames_ready"}), file=stderr, flush=True)
    del reader
    with torch.device("meta"):
        encoder = vit_large(img_size=224, patch_size=16, num_frames=16, tubelet_size=2,
                            uniform_power=True, use_sdpa=True, use_SiLU=False, tight_SiLU=False)
        probe = AttentiveClassifier(embed_dim=encoder.embed_dim, num_heads=encoder.num_heads,
                                    depth=1, num_classes=174)
    encoder = load_module("/checkpoint/backbone.pth.tar", "target_encoder", encoder)
    probe = load_module("/checkpoint/probe.pth.tar", "classifier", probe)
    aggregate = ClipAggregation(SerialEncoder(encoder), tubelet_size=2,
                                attend_across_segments=True).eval()
    transform = EvalVideoTransform(num_views_per_clip=3, short_side_size=224)
    clips = {"ordered": raw, "frame_7_repeated": np.repeat(anchor, 32, axis=0)}
    for mode in clips if clip_index % 2 == 0 else reversed(clips):
        frames = clips[mode]
        start = monotonic_ns()
        with torch.inference_mode():
            answer = predict(aggregate, probe, transform, [frames[:16], frames[16:]])
        groups = ([segment.tolist() for segment in indices] if mode == "ordered" else
                  [[row["control_frame"]] * 16 for _ in range(2)])
        answer.update(id=row["id"], mode=mode, source_video_sha256=source_sha,
                      frame_indices=groups, raw_frame_sha256=sha256(frames.tobytes()).hexdigest(),
                      control_frame_sha256=sha256(anchor.tobytes()).hexdigest(),
                      elapsed_ns=monotonic_ns() - start,
                      peak_rss_kib=resource.getrusage(resource.RUSAGE_SELF).ru_maxrss)
        print(json.dumps(answer, sort_keys=True), flush=True)


if __name__ == "__main__":
    main()
