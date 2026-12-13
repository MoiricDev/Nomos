"""Use the released model for direct, single-step, and respaced recovery."""

from contextlib import redirect_stdout
import json
from pathlib import Path
import sys

import torch
from transformers import BertConfig

from denoising import STEPS, TIMESTEP, diffusion
from improved_diffusion.transformer_model2 import TransformerNetModel2


def main():
    torch.set_num_threads(4)
    torch.set_num_interop_threads(1)
    config = BertConfig.from_json_file("/assets/bert.json")
    config._attn_implementation = "eager"
    config.hidden_dropout_prob = 0.1
    with redirect_stdout(sys.stderr), torch.no_grad():
        model = TransformerNetModel2(
            in_channels=16, model_channels=128, out_channels=16, num_res_blocks=2,
            attention_resolutions=(0, 0, 0), dropout=0.1, num_heads=4, use_scale_shift_norm=True,
            config=config, training_mode="e2e", vocab_size=821, experiment_mode="lm", logits_mode=1,
        ).eval()
        weights = torch.load("/assets/ema_0.9999_200000.pt", map_location="cpu",
                             weights_only=True, mmap=True)
        model.load_state_dict(weights, strict=True)
        del weights
        noisy = torch.load("/input.pt", map_location="cpu", weights_only=True)
        assert noisy.shape == (8, 64, 16) and torch.isfinite(noisy).all()
        labels = torch.full((8,), TIMESTEP * (1000.0 / 2000))
        one_step = model(noisy, labels)
        table = model.word_embedding.weight

        def round_nearest(vectors, _timestep):
            return table[torch.cdist(vectors, table[None]).argmin(dim=-1)]

        sampler = diffusion(spaced=True)
        restored = noisy.clone()
        for index in reversed(range(len(STEPS))):
            result = sampler.ddim_sample(
                model, restored, torch.full((8,), index, dtype=torch.long),
                clip_denoised=False, denoised_fn=round_nearest, eta=0,
            )
            restored = result["sample"]
        representations = {"direct": noisy, "one_step": one_step, "ddim": restored}
        assert all(torch.isfinite(values).all() for values in representations.values())
        predictions = {name: model.get_logits(values).argmax(dim=-1).tolist()
                       for name, values in representations.items()}
    print(json.dumps(predictions, separators=(",", ":")))


if __name__ == "__main__":
    main()
