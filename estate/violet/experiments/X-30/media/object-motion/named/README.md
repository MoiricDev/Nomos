# X-30 named object motion

The detector produces zero-shot spatial evidence for a supplied object name at
frames 0, 10, 20, and 30 of each 31-frame RGB clip. It uses the Apache-2.0
Grounding DINO Tiny checkpoint at revision
`a2bb814dd30d776dcf7e30523b00659f4f141c71`. The runner checks the complete
release manifest and local safetensors against pinned SHA-256 digests. It uses
the reviewed X-31 CUDA runtime and the Transformers 4.57.6 overlay shared by
the X-30 seeded adapter. [Pinned Grounding DINO release](https://huggingface.co/IDEA-Research/grounding-dino-tiny/tree/a2bb814dd30d776dcf7e30523b00659f4f141c71)

The host verifies the projected clip manifests and packed RGB hashes, then
stages the four checkpoint images for one orientation at a time. Each
network-isolated sandbox receives the staged images, its lane's manifest,
candidate source, approved model files, and reviewed runtime. The object query
is a lowercase sequence of alphanumeric words, supplied to the processor as
`<query>.` for each image.

The native image processor uses a 384-pixel short edge and a 684-pixel long-edge
limit, yielding 384 × 682 inputs for the projected 144 × 256 frames. Each clip
is evaluated in one four-image batch with native BF16 CUDA, deterministic
PyTorch operations, and eager attention. The native postprocessor keeps boxes
with a maximum token probability strictly above 0.40. The postprocessor decodes
text labels at a 0.30 token probability threshold.
The adapter clips normalized `xyxy` coordinates to the image, rounds edges and
scores to integer parts per million, discards zero-area boxes, and keeps up to
five distinct boxes per checkpoint ordered by score and then original model
query order. [Transformers Grounding DINO documentation](https://huggingface.co/docs/transformers/v4.57.3/model_doc/grounding-dino)

The study GPU worker invokes the detector from a sealed revision and a
current-boot qualification with a 3,584 MiB GPU limit.

```sh
python3 -B experiments/X-30/media/object-motion/named/invoke_detector.py \
  PROJECTION_ROOT BINDING_SHA CHECKPOINT_RELEASE RELEASE_SHA OUTPUT
```

The output directory contains one JSON Lines file per orientation. Each row
contains `id`, `rgb_sha256`, and four arrays of `{box_ppm, score_ppm}` detections
in checkpoint order. Each orientation's stderr and the invocation receipt
record ordered source image and model tensor hashes, timing, runtime identity,
and peak resource use.
