# Public JEPA checkpoints considered

The executable endpoint uses Meta’s V-JEPA 2 ViT-L/16 256-pixel model with its
released SSv2 attentive classification head. The checkpoint contains encoder,
predictor, pooling and classifier tensors. Classification exercises the encoder,
pooler and classifier. The upstream classifier implementation skips prediction.
[Checkpoint release](https://huggingface.co/facebook/vjepa2-vitl-fpc16-256-ssv2/tree/4aa02df83918538fc21cfaf576382fa20e489a80) · [Meta’s SSv2 configuration](https://github.com/facebookresearch/vjepa2/blob/204698b45b3712590f06245fbfba32d3be539812/configs/inference/vitl/ssv2.yaml)

Meta’s original V-JEPA ViT-L release lists a 224-pixel backbone and a separate
SSv2 attentive probe. A HEAD request to the official probe artifact returned
HTTP 200 with 144,930,283 bytes. An original V-JEPA comparison would require
loading that backbone and probe, using the release’s 224-pixel preprocessing,
and reusing the same validation clips to measure both endpoints. The original
reported 69.5% is a 16-frame, two-clip, three-view result.
[Meta’s V-JEPA model zoo](https://github.com/facebookresearch/jepa#model-zoo) · [Official ViT-L SSv2 probe](https://dl.fbaipublicfiles.com/jepa/vitl16/ssv2-probe.pth.tar)

Meta’s inspected I-JEPA ViT-H/14 Hugging Face release supplies a 2,523,108,984
byte feature-extraction checkpoint. The files and intended-use description
specify the encoder and input processor. An executable image classification
comparison would require a matching released or separately trained classifier
and a disjoint labeled image panel. Its image endpoint measures a different
modality from the video panel.
[Meta’s I-JEPA release](https://huggingface.co/facebook/ijepa_vith14_1k/tree/f157467ea509bc356ff9f61fd3c0d840eec5e04e)
