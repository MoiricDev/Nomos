#!/usr/bin/env python3
"""Generate one CPU TinyStories sample using the pinned NCM generator and learned tokenizer."""
import argparse
import json
import os
from pathlib import Path
import sys

import torch
from omegaconf import OmegaConf
from registry import CATALOG, DEFAULT_ROOT, baseline


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=DEFAULT_ROOT)
    parser.add_argument("--weights", type=Path, help="bundle directory of an editable TinyStories variant")
    parser.add_argument("--seed", type=int, default=42)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    bundle = next(b for b in json.loads(CATALOG.read_text())["bundles"] if b["id"] == "ncm-tinystories")
    org, repo, _, rev = bundle["implementation"].removeprefix("https://github.com/").split("/")
    sys.path.insert(0, str(args.root / "implementations" / org / repo / rev))
    from models.next_concept import NextConceptTransformer
    from tokenization.vqvae_tokenizer import VQVAETokenizer

    os.environ["TORCH_FORCE_WEIGHTS_ONLY_LOAD"] = "1"
    path = (args.weights or baseline(args.root, bundle)) / "tinystories"
    conf = OmegaConf.load(path / "config.yaml")
    conf.tokenizer.vqvae.checkpoint_path = str(path / conf.checkpoints.tokenizer)
    conf.tokenizer.pre_tokenizer.vocab_file_path = str(path / conf.checkpoints.bpe_vocab)
    conf.tokenizer.pre_tokenizer.merges_file_path = str(path / conf.checkpoints.bpe_merges)
    torch.set_num_threads(4)
    codec = VQVAETokenizer.from_config(conf.tokenizer)
    codec.vqvae.eval()
    generator = NextConceptTransformer(vqvae_local=codec.vqvae, config=conf.model)
    checkpoint = torch.load(path / conf.checkpoints.generator, map_location="cpu", weights_only=True)
    generator.load_state_dict(checkpoint["model"], strict=True)
    generator.eval()
    eos = codec.pre_tokenizer.eos_token_id
    torch.manual_seed(args.seed)
    with torch.inference_mode():
        first = torch.multinomial(checkpoint["inference"]["level0_unigram"].float(),
                                  codec.vqvae.vq.levels[0], replacement=True).view(1, -1)
        setting = conf.generation
        codes = generator.generate(first, torch.tensor([[eos]]), temperature=setting.temperature,
                                   top_k=setting.top_k, top_p=setting.top_p,
                                   cfg_scale=setting.cfg_scale, cfg_null_eos=eos)
        _, levels = codec.vqvae.vq.idx_to_zhats(codes, return_zlevels=True)
        tokens = codec.vqvae.decoder(levels[-1]).argmax(-1)[0].tolist()
    if eos in tokens:
        tokens = tokens[:tokens.index(eos)]
    tokens = [t for t in tokens if t != codec.pre_tokenizer.pad_token_id]
    sample = codec.pre_tokenizer.decode(tokens, skip_special_tokens=True)
    if not sample.strip():
        raise ValueError("Empty decoded sample")
    result = {"seed": args.seed, "levels": len(levels), "text_tokens": len(tokens), "sample": sample}
    print(json.dumps(result, indent=2))
    if args.output:
        with args.output.open("x") as handle:
            json.dump(result, handle, indent=2)
            handle.write("\n")


if __name__ == "__main__":
    main()
