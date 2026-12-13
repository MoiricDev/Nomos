# X-29 V-JEPA 2 video feasibility

This evaluation loads Meta’s released ViT-L/16 256-pixel V-JEPA 2 encoder and
SSv2 attentive classification head as one 174-way checkpoint. It compares
video classification from 16 chronological sampled RGB frames with the same
model and tensor shape repeating frame 7. This evaluation exercises the
released encoder and head in batch one on four local physical CPU cores.
[Official checkpoint](https://huggingface.co/facebook/vjepa2-vitl-fpc16-256-ssv2/tree/4aa02df83918538fc21cfaf576382fa20e489a80) · [Meta evaluation code](https://github.com/facebookresearch/vjepa2/tree/main/evals/video_classification_frozen)

The public panel freezes the first four distinct annotated classes encountered
in archive member order among official validation IDs absent from the training
annotations, each with at least 16 decodable frames. FFmpeg decodes the actual
WEBM file. The candidate sees case ID, decoded source frame sequence and its
integrity digest. Source IDs and validation labels remain outside its sandbox.
For each clip, the two conditions use the same processor, model, label set and
resolution, and their execution order alternates. Encoder and logit hashes
measure whether the two conditions actually reached different native states.
[Qualcomm dataset description](https://www.qualcomm.com/developer/software/something-something-v-2-dataset) · [Pinned archive mirror](https://huggingface.co/datasets/morpheushoc/something-something-v2/tree/bc4a6e2b1c32e0b3608baf1d1a837b582f0057a8)

Top-1 and top-5 accuracy are descriptive on four public validation clips.
These clips are held out by the dataset’s train/validation split. The
checkpoint is published as an SSv2 model. This test exercises single-view
inference and does not estimate a multi-view validation score, new-dataset
transfer or the predictor’s quality.
