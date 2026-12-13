"""Run the released XSum VQ-VAE encoder and decoder on the projected fixture."""

import json
from pathlib import Path
import sys
from time import monotonic

from omegaconf import OmegaConf
import torch
import transformers

sys.path.insert(0, "/inputs/native")
from tokenization.vqvae_tokenizer import VQVAETokenizer


def write(path, data):
    with Path(path).open("x", encoding="utf-8") as output:
        json.dump(data, output, indent=2, sort_keys=True)
        output.write("\n")


def main():
    torch.set_num_threads(4)
    torch.set_num_interop_threads(1)
    started = monotonic()
    config = OmegaConf.load("/inputs/config.yaml")
    config.tokenizer.vqvae.checkpoint_path = "/inputs/tokenizer.pt"
    config.tokenizer.pre_tokenizer.model_id = "/inputs/gpt2"
    codec = VQVAETokenizer.from_config(config.tokenizer)
    vae, bpe = codec.vqvae.eval(), codec.pre_tokenizer
    levels = list(vae.vq.levels)
    assert levels == [4, 6, 10, 14, 20, 26, 32, 40, 48]
    assert vae.context_length == 48
    assert (bpe.eos_token_id, bpe.pad_token_id) == (50256, 50257)
    weight = next(vae.parameters())
    assert (weight.device.type, weight.dtype) == ("cpu", torch.float32)
    load_ms = round((monotonic() - started) * 1000)
    sizes = list(config.tokenizer.vqvae.vqvae_vocab_size)
    assert sizes == [4096] * len(levels)

    rows = [tuple(line.split("\t")) for line in Path("/inputs/public.tsv").read_text().splitlines()]
    assert len(rows) == len({case_id for case_id, _ in rows}) == 6
    recorded = []
    elapsed = []
    with torch.inference_mode():
        for case_id, text in rows:
            started = monotonic()
            pre_ids = bpe.encode(text)
            assert 0 < len(pre_ids) < vae.context_length
            assert bpe.decode(pre_ids) == text
            padded = codec._adjust_length(pre_ids)
            assert padded == [pre_ids + [bpe.pad_token_id] * (vae.context_length - len(pre_ids))]
            flat = codec.encode_pre_tokenized(pre_ids)
            encoded = monotonic()
            assert len(flat) == sum(levels)
            codes = torch.tensor([flat], dtype=torch.long)
            full_ids = vae.decode(codes).argmax(dim=-1)[0].tolist()
            _, reconstructed_levels = vae.vq.idx_to_zhats(codes, return_zlevels=True)
            tokens_by_level = [vae.decoder(level).argmax(dim=-1)[0].tolist()
                               for level in reconstructed_levels[:-1]]
            tokens_by_level.append(full_ids)
            decoded = monotonic()
            offset = 0
            per_level = []
            for width, size, ids in zip(levels, sizes, tokens_by_level, strict=True):
                assert len(ids) == width
                indices = flat[offset:offset + width]
                assert all(0 <= index < size for index in indices)
                offset += width
                per_level.append({
                    "width": width,
                    "codes": indices,
                    "decoded_ids": ids,
                    "decoded_text": bpe.decode(ids, skip_special_tokens=True),
                    "decoded_unknown_ids": [i for i in ids if i >= len(bpe.hf_tokenizer)],
                })
            recorded.append({
                "id": case_id,
                "source": text,
                "pre_token_ids": pre_ids,
                "padded_token_ids": padded[0],
                "levels": per_level,
            })
            elapsed.append({"id": case_id, "encode_ms": round((encoded - started) * 1000),
                            "decode_ms": round((decoded - encoded) * 1000)})
    write("/outputs/raw.json", {
        "torch": torch.__version__,
        "transformers": transformers.__version__,
        "dtype": "float32",
        "device": "cpu",
        "threads": torch.get_num_threads(),
        "interop_threads": torch.get_num_interop_threads(),
        "batch_size": 1,
        "context_length": vae.context_length,
        "pad_id": bpe.pad_token_id,
        "eos_id": bpe.eos_token_id,
        "level_widths": levels,
        "codebook_sizes": sizes,
        "rows": recorded,
    })
    write("/outputs/timing.json", {"load_ms": load_ms, "cases": elapsed})


if __name__ == "__main__":
    main()
