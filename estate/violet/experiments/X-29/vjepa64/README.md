# V-JEPA 2 ViT-L/16 at 256 pixels and 64 frames

**Blocked for author-native scored replay.** Meta’s 64-frame ViT-L/256 artifact contains the frozen video encoder and latent predictor. Its configuration declares `VJEPA2Model` with no task labels. A bounded HTTP range read of the actual safetensors header found 388 encoder tensors and 199 predictor tensors. The same check on the released 16-frame SSv2 package found the attentive pooler and the 174-class classifier weight and bias. [64-frame release](https://huggingface.co/facebook/vjepa2-vitl-fpc64-256/tree/b3c1679b7c34d3255ef3547f27c7b226aefab26f) · [16-frame archive](https://huggingface.co/facebook/vjepa2-vitl-fpc16-256-ssv2/tree/4aa02df83918538fc21cfaf576382fa20e489a80)

| Meta’s released probe | Configured input frames per clip |
| --- | ---: |
| ViT-L/256, Something-Something V2 | 16 |
| ViT-L/256, Diving48 | 32 |
| ViT-L/256, EPIC-KITCHENS-100 anticipation | 32 |
| ViT-g/384, Something-Something V2 | 64 |

The EPIC-KITCHENS-100 configuration separately sets the latent predictor’s `num_frames` to 64. The 64-frame inference ablation in the paper’s Figure 13 uses ViT-g at 256 pixels. [SSv2 ViT-L inference](https://github.com/facebookresearch/vjepa2/blob/204698b45b3712590f06245fbfba32d3be539812/configs/inference/vitl/ssv2.yaml) · [Diving48 ViT-L inference](https://github.com/facebookresearch/vjepa2/blob/204698b45b3712590f06245fbfba32d3be539812/configs/inference/vitl/diving48.yaml) · [EPIC-KITCHENS ViT-L inference](https://github.com/facebookresearch/vjepa2/blob/204698b45b3712590f06245fbfba32d3be539812/configs/inference/vitl/ek100.yaml) · [SSv2 ViT-g inference](https://github.com/facebookresearch/vjepa2/blob/204698b45b3712590f06245fbfba32d3be539812/configs/inference/vitg-384/ssv2.yaml) · [Paper, Appendix A.4.3](https://arxiv.org/html/2506.09985v1)

Reopen this endpoint when an author-released head is available for 64 observed frames with this backbone. At that point, pin its task and evaluation split and qualify a batch-one run and paired frame-order control under the shared CPU cap. This check consumed only public metadata and archive headers. Model execution, CPU fit, and task scoring remain unmeasured. [Source identities and terminal evidence](runs/qualification-v1/fabric-payload.json) · [Signed Fabric readback](runs/qualification-v1/fabric-readback.json)
