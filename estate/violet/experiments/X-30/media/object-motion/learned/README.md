# Box-seeded SAM 2.1 tracker

This arm runs the released Apache-2.0 checkpoint
`facebook/sam2.1-hiera-tiny` at revision
`de431c4043854a71d8101e17995dfe596bf101a5`. The model safetensors SHA-256 is
`48c14467e5cf9e51870511feb72c89688e82dd74523142c0538b663e193ac2a7`.

From the Violet checkout, specify the reviewed GPU profile and a fresh
worker receipt path. The profile binds the launcher and its data arguments to
the qualified 3,584 MiB GPU worker.

```sh
checkout="$(pwd -P)"
workflow/run-gpu --receipt WORKER_RECEIPT --build-receipt GPU_PROFILE -- \
  /usr/bin/python3.14 -I -B "$checkout/experiments/X-30/media/object-motion/learned/invoke.py" \
  PROJECTION_ROOT BINDING_SHA256 CHECKPOINT_RELEASE CHECKPOINT_RELEASE_SHA256 OUTPUT
```

The release manifest sits next to its `checkpoint/` directory. The host checks
the committed adapter, release files, reviewed X-31 CUDA runtime and Pillow,
and the staged Transformers 4.57.6, tokenizers 0.22.2 and torchvision
0.23.0+cpu package trees. GPU inference uses PyTorch 2.8.0+cu126, BF16 and
fused scaled dot-product attention. The command shares a 600-second deadline
across both orientations and their checks.

Each orientation starts its own offline process with one copy of the model.
It receives that orientation's `clips.json` and 1–18 named RGB files. Each clip
contains 31 ordered RGB24 frames at 256×144 and one slot-0 box. The tracker
starts a new SAM video session for each clip and prompts object 1 with the
seed box in source pixel coordinates. It streams all 31 frames through SAM
at the released 1024×1024 input size, with video and tracking state stored on
the CPU. The orientation comes from the projected frame order.

The raw replies in `forward.jsonl` and `reverse.jsonl` preserve manifest order.
Each row contains `id`, `rgb_sha256`, and `arms.learned` with boxes or `null`
at slots 0, 10, 20 and 30. Slot 0 copies the supplied integer-millionth box
exactly. For the other slots, the processor resizes mask logits to the source
dimensions. The tracker bounds all strictly positive pixels using exclusive
right and bottom edges and rounds each edge to the nearest millionth of the
corresponding frame dimension. An empty or fully foreground mask gives
`null`.

`receipt.json` records source and artifact digests, lane wall times and
prediction digests, the loaded model and GPU configuration, CUDA memory peaks
and ordered RGB frame digests. The lane `.stderr` files retain matching
sandbox readbacks and process diagnostics. The host seals the two prediction
files after it validates both lanes.
