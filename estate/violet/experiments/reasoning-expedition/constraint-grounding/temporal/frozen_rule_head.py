"""Fit a low-rank rule proposer without updating the donor checkpoint."""

import argparse
from hashlib import file_digest, sha256
import json
import os
from pathlib import Path
import re

from safetensors.torch import save_file
import torch
from transformers import AutoConfig, AutoModel, AutoTokenizer


SEED = 117
RANK = 4
FEATURES = 896
BATCH = 8


def read_rows(path, labeled):
    rows = [line.split("\t") for line in path.read_text().splitlines()]
    if not rows or any(len(row) != 2 + labeled or not all(row) for row in rows):
        raise ValueError(f"Invalid TSV: {path}")
    if len({row[0] for row in rows}) != len(rows):
        raise ValueError(f"Repeated row ID: {path}")
    return rows


def digest(path):
    with path.open("rb") as stream:
        return file_digest(stream, "sha256").hexdigest()


@torch.inference_mode()
def encode(model, tokenizer, prompts, token_limit):
    vectors = []
    for start in range(0, len(prompts), BATCH):
        batch = prompts[start:start + BATCH]
        tokens = tokenizer(batch, return_tensors="pt", padding=True, add_special_tokens=False)
        if tokens.input_ids.shape[1] > token_limit:
            raise ValueError(f"Prompt exceeds {token_limit} tokens")
        hidden = model(**tokens, use_cache=False).last_hidden_state
        last = tokens.attention_mask.sum(dim=1) - 1
        vectors.append(hidden[torch.arange(len(batch)), last, :].float())
    return torch.cat(vectors)


@torch.inference_mode()
def original_choice(model, tokenizer, evaluation, labels):
    if not model.config.tie_word_embeddings or len(labels) > 26:
        raise ValueError("Original choice needs a tied output head and at most 26 formula labels")
    letters = [chr(ord("A") + i) for i in range(len(labels))]
    ids = [tokenizer.encode(" " + letter, add_special_tokens=False) for letter in letters]
    if any(len(tokens) != 1 for tokens in ids) or len({t[0] for t in ids}) != len(labels):
        raise ValueError("Choice letters must each be a single distinct token")
    deck = "\n".join(f"{letter}. {rule}" for letter, rule in zip(letters, labels))
    prompts = []
    for _, text in evaluation:
        query = (f"Select the temporal logic formula for this room instruction: {text}\n"
                 "The prefix operators are F (eventually), G (always), & (and), "
                 "! (not), and | (or). Return one formula letter.\n" + deck)
        prompts.append(tokenizer.apply_chat_template(
            [{"role": "user", "content": query}], tokenize=False, add_generation_prompt=True,
        ) + "Choice:")
    h = encode(model, tokenizer, prompts, 512)
    selected = model.get_input_embeddings().weight[[t[0] for t in ids]].float()
    logits = h @ selected.T
    if not torch.isfinite(logits).all():
        raise ValueError("Nonfinite original choice scores")
    return [labels[i] for i in logits.argmax(dim=1).tolist()]


def lexical_features(texts):
    output = torch.zeros((len(texts), FEATURES))
    for i, text in enumerate(texts):
        tokens = re.findall(r"[a-z0-9]+", text.lower())
        grams = tokens + [f"{a} {b}" for a, b in zip(tokens, tokens[1:])]
        for gram in grams:
            key = int.from_bytes(sha256(gram.encode()).digest()[:4])
            output[i, key % FEATURES] += (-1.0 if key & (1 << 31) else 1.0)
    return output


def fit(features, targets, evaluation, classes):
    torch.manual_seed(SEED)
    scale = features.square().mean().sqrt().clamp_min(1e-8)
    head = torch.nn.Sequential(
        torch.nn.Linear(FEATURES, RANK, bias=False),
        torch.nn.Linear(RANK, classes),
    )
    optimizer = torch.optim.AdamW(head.parameters(), lr=0.025)
    for _ in range(100):
        optimizer.zero_grad()
        loss = torch.nn.functional.cross_entropy(head(features / scale), targets)
        loss.backward()
        optimizer.step()
    with torch.no_grad():
        logits = head(evaluation / scale)
    if not torch.isfinite(logits).all():
        raise ValueError("Nonfinite logits")
    return head, scale, logits


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("checkpoint", "train", "evaluate", "output"):
        parser.add_argument(name, type=Path)
    parser.add_argument("--weights-sha256", required=True)
    parser.add_argument("--threads", type=int, default=1)
    parser.add_argument("--original-choice", action="store_true")
    args = parser.parse_args()
    training = read_rows(args.train, labeled=True)
    evaluation = read_rows(args.evaluate, labeled=False)
    if {r[0] for r in training} & {r[0] for r in evaluation}:
        raise ValueError("Training and evaluation share a row")
    if {r[1].strip().lower() for r in training} & {r[1].strip().lower() for r in evaluation}:
        raise ValueError("Training and evaluation share an instruction")
    weights = args.checkpoint / "model.safetensors"
    if digest(weights) != args.weights_sha256:
        raise ValueError("Checkpoint digest mismatch")
    if not 1 <= args.threads <= len(os.sched_getaffinity(0)):
        raise ValueError("Thread count exceeds the allocated CPUs")
    torch.set_num_threads(args.threads)
    torch.set_num_interop_threads(1)
    torch.use_deterministic_algorithms(True)
    texts = [row[1] for row in training + evaluation]
    prompts = ["Navigation instruction: " + text for text in texts]
    labels = sorted({row[2] for row in training})
    config = AutoConfig.from_pretrained(args.checkpoint, local_files_only=True)
    if config.model_type != "qwen2" or config.hidden_size != FEATURES:
        raise ValueError("Unqualified donor architecture")
    tokenizer = AutoTokenizer.from_pretrained(args.checkpoint, local_files_only=True)
    tokenizer.padding_side = "right"
    model = AutoModel.from_pretrained(
        args.checkpoint, config=config, torch_dtype=torch.float32,
        local_files_only=True, use_safetensors=True, attn_implementation="eager",
    ).eval()
    pretrained = encode(model, tokenizer, prompts, 128)
    original = original_choice(model, tokenizer, evaluation, labels) if args.original_choice else None
    embeddings = model.get_input_embeddings().weight.detach()
    del model
    torch.manual_seed(SEED)
    model = AutoModel.from_config(config, torch_dtype=torch.float32,
                                  attn_implementation="eager").eval()
    with torch.no_grad():
        model.get_input_embeddings().weight.copy_(embeddings)
    del embeddings
    reset = encode(model, tokenizer, prompts, 128)
    del model

    indices = {label: i for i, label in enumerate(labels)}
    targets = torch.tensor([indices[row[2]] for row in training])
    boundary = len(training)
    args.output.mkdir()
    results = {
        "schema": "violet-frozen-rule-proposals-v1",
        "seed": SEED,
        "rank": RANK,
        "threads": args.threads,
        "labels": labels,
        "train_rows": boundary,
        "sha256": {
            "source": digest(Path(__file__)),
            "weights": args.weights_sha256,
            "train": digest(args.train),
            "evaluate": digest(args.evaluate),
            "config": digest(args.checkpoint / "config.json"),
            "tokenizer": digest(args.checkpoint / "tokenizer.json"),
            "tokenizer_config": digest(args.checkpoint / "tokenizer_config.json"),
        },
        "predictions": {row[0]: {} for row in evaluation},
    }
    if original is not None:
        for row, label in zip(evaluation, original):
            results["predictions"][row[0]]["original"] = label
    for name, features in (("pretrained", pretrained), ("reset", reset),
                           ("lexical", lexical_features(texts))):
        # Leave inference mode storage before autograd saves the readout input.
        head, scale, logits = fit(features[:boundary].clone(), targets,
                                  features[boundary:], len(labels))
        path = args.output / f"{name}.safetensors"
        save_file({**head.state_dict(), "input_scale": scale.reshape(1)}, path)
        results["sha256"][name] = digest(path)
        for row, index in zip(evaluation, logits.argmax(dim=1).tolist()):
            results["predictions"][row[0]][name] = labels[index]
    (args.output / "proposals.json").write_text(json.dumps(results, indent=2, sort_keys=True) + "\n")


if __name__ == "__main__":
    main()
