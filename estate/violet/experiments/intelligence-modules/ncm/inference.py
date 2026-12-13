"""CPU load, tokenization and decoding for released Next Concept Models."""

from omegaconf import OmegaConf
from transformers import AutoTokenizer
import torch


class Ncm:
    def __init__(self, weights, gpt2_tokenizer, *, threads=4):
        from models.next_concept import NextConceptTransformer
        from tokenization.vqvae_tokenizer import VQVAETokenizer

        torch.set_num_threads(threads)
        self.conf = conf = OmegaConf.load(weights / "config.yaml")
        conf.tokenizer.vqvae.checkpoint_path = str(weights / conf.checkpoints.tokenizer)
        for key, name in (("vocab_file_path", "bpe_vocab"), ("merges_file_path", "bpe_merges")):
            if name in conf.checkpoints:
                conf.tokenizer.pre_tokenizer[key] = str(weights / conf.checkpoints[name])
        self.article_tokenizer = None
        if gpt2_tokenizer is not None:
            conf.tokenizer.pre_tokenizer.model_id = str(gpt2_tokenizer)
            # The released source encoder has no added PAD special token.
            self.article_tokenizer = AutoTokenizer.from_pretrained(gpt2_tokenizer, local_files_only=True)

        self.codec = VQVAETokenizer.from_config(conf.tokenizer)
        self.codec.vqvae.eval()
        self.model = NextConceptTransformer(vqvae_local=self.codec.vqvae, config=conf.model)
        checkpoint = torch.load(weights / conf.checkpoints.generator, map_location="cpu", weights_only=True)
        self.model.load_state_dict(checkpoint["model"], strict=True)
        self.model.eval()
        self.inference = checkpoint.get("inference", {})
        self.eos = self.codec.pre_tokenizer.eos_token_id
        self.pad = self.codec.pre_tokenizer.pad_token_id

    def article_prefix(self, text):
        tokens = self.article_tokenizer(text)["input_ids"]
        width = self.conf.model.prefix_len
        return (tokens[:width] + [self.pad] * width)[:width], len(tokens)

    def board_prefix(self, cells):
        board = "|".join(cells[i:i + 9] for i in range(0, 81, 9))
        return self.codec.pre_tokenizer.encode(f"<BOS>{board}<BOS>")

    def story(self, seed):
        torch.manual_seed(seed)
        distribution = self.inference["level0_unigram"].float()
        count = self.codec.vqvae.vq.levels[0]
        level0 = torch.multinomial(distribution, count, replacement=True).view(1, -1)
        return self.generate([[self.eos]], level0)[0]

    @torch.inference_mode()
    def generate(self, prefixes, level0=None):
        settings = self.conf.generation
        codes = self.model.generate(level0, torch.tensor(prefixes, dtype=torch.long),
                                    temperature=settings.temperature, top_k=settings.top_k,
                                    top_p=settings.top_p, cfg_scale=settings.cfg_scale, cfg_null_eos=self.eos)
        _, levels = self.codec.vqvae.vq.idx_to_zhats(codes, return_zlevels=True)
        logits = self.codec.vqvae.decoder(levels[-1])
        tokens = (self.summary_tokens(logits) if self.conf.task == "xsum" else logits.argmax(-1))
        return [(self.decode(sequence), sequence) for sequence in tokens.tolist()]

    def summary_tokens(self, logits):
        # The released XSum decoder penalizes excess token frequency and recent repetitions.
        steps = logits.shape[1]
        scores = logits.double()
        allowance = self.inference["token_unigram"][:logits.shape[2]].double() * steps
        weight = self.conf.generation.frequency_penalty
        deficit = self.conf.generation.frequency_deficit
        strength, window, decay = map(float, self.conf.generation.adjacency_penalty.split(","))
        counts = torch.zeros_like(scores[:, 0, :])
        selected = []
        for index in range(steps):
            remaining = allowance - counts
            current = scores[:, index, :] - weight * (-remaining).clamp_min(0.0)
            current += deficit * ((steps - index) / steps) * remaining.clamp_min(0.0)
            for distance, token in enumerate(reversed(selected[-int(window):])):
                current.scatter_add_(1, token, torch.full_like(token, -strength * decay ** distance,
                                                              dtype=torch.float64))
            token = current.argmax(-1, keepdim=True)
            selected.append(token)
            counts.scatter_add_(1, token, torch.ones_like(token, dtype=torch.float64))
        return torch.cat(selected, dim=1)

    def decode(self, tokens):
        if self.conf.generation.get("cut_at_eos", True) and self.eos in tokens:
            tokens = tokens[:tokens.index(self.eos)]
        return self.codec.pre_tokenizer.decode([t for t in tokens if t not in (self.eos, self.pad)],
                                               skip_special_tokens=True)

    def predict(self, model, cases, batch_size, *, sudoku_difficulty="easy"):
        expected_task = {"xsum": "xsum", "tinystories": "tinystories", "sudoku": f"sudoku-{sudoku_difficulty}"}[model]
        if self.conf.task != expected_task:
            raise ValueError(f"Expected {expected_task} checkpoint, weight config declares {self.conf.task}")
        keys, values = zip(*cases)
        if model == "tinystories":
            native = [self.story(seed) for seed in values]
            trace = [{"id": identifier, "seed": seed, "prefix_ids": [self.eos]} for identifier, seed in cases]
            kind, field = "story", "text"
        else:
            torch.manual_seed(0)
            if model == "xsum":
                prefixes, lengths = zip(*(self.article_prefix(value) for value in values))
                kind, field = "summary", "text"
            else:
                prefixes = [self.board_prefix(value) for value in values]
                lengths = list(map(len, prefixes))
                kind, field = "sudoku_solution", "cells"
            trace = [{"id": key, "prefix_ids": prefix, "source_tokens": length}
                     for key, prefix, length in zip(keys, prefixes, lengths, strict=True)]
            native = []
            for offset in range(0, len(prefixes), batch_size):
                native.extend(self.generate(prefixes[offset:offset + batch_size]))
        predictions = []
        for key, (text, raw_ids), record in zip(keys, native, trace, strict=True):
            record.update(raw_ids=raw_ids, decoded=text)
            # Native Sudoku validity checks remove only the row separators.
            value = text.replace("|", "") if model == "sudoku" else text
            predictions.append({"id": key, "prediction": {"kind": kind, field: value}})
        return predictions, trace
