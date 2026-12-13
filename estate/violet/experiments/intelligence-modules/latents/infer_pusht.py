"""Apply the released LeWM encoder and predictor to observed PushT windows."""
import argparse
import base64
from io import BytesIO
import json
import sys
import time

import numpy as np
from PIL import Image
import torch
from torch import nn
from transformers import ViTConfig, ViTModel

from lewm_jepa import JEPA
from lewm_module import ARPredictor, Embedder, MLP
from stage_trace import once, record


def load():
    with open("/config.json") as source:
        config = json.load(source)
    for settings in config.values():
        if isinstance(settings, dict):
            settings.pop("_target_", None)
    image = config["encoder"]
    if image["size"] != "tiny" or image["pretrained"] or image["use_mask_token"]:
        raise ValueError("unsupported released encoder configuration")
    encoder_config = ViTConfig(
        hidden_size=192, num_hidden_layers=12, num_attention_heads=3, intermediate_size=768,
        image_size=image["image_size"], patch_size=image["patch_size"],
    )
    encoder = ViTModel(encoder_config, add_pooling_layer=False, use_mask_token=False)
    for name in ("projector", "pred_proj"):
        if config[name].pop("norm_fn")["_target_"] != "torch.nn.BatchNorm1d":
            raise ValueError("expected released batch norm configuration")
    model = JEPA(
        encoder=encoder,
        predictor=ARPredictor(**config["predictor"]),
        action_encoder=Embedder(**config["action_encoder"]),
        projector=MLP(**config["projector"], norm_fn=nn.BatchNorm1d),
        pred_proj=MLP(**config["pred_proj"], norm_fn=nn.BatchNorm1d),
    )
    model.load_state_dict(torch.load("/weights", map_location="cpu", weights_only=True))
    return model.eval()


def image_tensor(encoded):
    with Image.open(BytesIO(base64.b64decode(encoded, validate=True))) as image:
        if image.size != (224, 224) or image.mode != "RGB":
            raise ValueError("expected a 224×224 RGB image")
        pixels = torch.from_numpy(np.array(image)).permute(2, 0, 1).float().div(255)
    mean = torch.tensor([0.485, 0.456, 0.406]).view(3, 1, 1)
    std = torch.tensor([0.229, 0.224, 0.225]).view(3, 1, 1)
    return (pixels - mean) / std


def run(model, case, mode, trace):
    if mode == "encode":
        if set(case) != {"kind", "image"} or case["kind"] != "pusht_target_image":
            raise ValueError("unexpected target image fields")
        pixels = image_tensor(case["image"]).unsqueeze(0).unsqueeze(0)
        return model.encode({"pixels": pixels})["emb"][0, 0]

    if (set(case) != {"kind", "history", "actions"} or case["kind"] != "pusht_next_embedding"
            or len(case["history"]) != 3):
        raise ValueError("expected three projected observation frames and their actions")
    pixels = torch.stack([image_tensor(image) for image in case["history"]]).unsqueeze(0)
    actions = torch.tensor(case["actions"], dtype=torch.float32)
    if actions.shape != (3, 10) or not torch.isfinite(actions).all():
        raise ValueError("expected three finite blocks of five two-dimensional actions")
    if trace:
        record("normalized_images", None, pixels)
        record("normalized_action_blocks", None, actions)
        once(model.encoder, "vit_cls", "encoder", lambda output: output.last_hidden_state[:, 0, :])
        once(model.projector, "history_embeddings", "projector")
        once(model.action_encoder, "action_embedding", "action_encoder")
        once(model.predictor, "causal_predictor", "predictor")
        once(model.pred_proj, "predicted_embeddings", "pred_proj")
    if mode == "shuffled":
        actions = actions.roll(1, dims=0)
    encoded = model.encode({"pixels": pixels, "action": actions.unsqueeze(0)})
    if mode == "persist":
        return encoded["emb"][0, -1]
    return model.predict(encoded["emb"], encoded["act_emb"])[0, -1]


@torch.inference_mode()
def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("native", "persist", "shuffled", "encode"))
    parser.add_argument("--trace", action="store_true")
    args = parser.parse_args()
    torch.manual_seed(0)
    torch.set_num_threads(4)
    torch.set_num_interop_threads(1)
    start = time.perf_counter()
    model = load()
    print(json.dumps({"load_seconds": time.perf_counter() - start}), file=sys.stderr, flush=True)
    for index, line in enumerate(sys.stdin):
        trace = args.trace and args.mode == "native" and index == 0
        item = json.loads(line)
        if set(item) != {"id", "case"}:
            raise ValueError("expected id and case only")
        start = time.perf_counter()
        embedding = run(model, item["case"], args.mode, trace)
        assert embedding.shape == (192,)
        if trace:
            record("next_embedding", "pred_proj", embedding)
        print(json.dumps({"id": item["id"], "prediction": {
            "kind": "latent_embedding", "embedding": embedding.tolist(),
        }}, allow_nan=False), flush=True)
        print(json.dumps({"id": item["id"], "inference_seconds": time.perf_counter() - start}),
              file=sys.stderr, flush=True)


if __name__ == "__main__":
    main()
