"""Intervene on six latent feedback inputs without changing each native decoder."""
import argparse
import json
import sys
import time

from infer_text import (
    AutoTokenizer, LATENT_STEPS, codi_output, coconut_output, load_codi, load_coconut, torch,
)
from stage_trace import record


def intervene(mode, vector):
    if mode == "zero":
        return torch.zeros_like(vector)
    if mode == "shift":
        return vector.roll(137, dims=-1)
    return vector


def coconut(question, tokenizer, loaded, mode, first):
    model = loaded[0]
    cached_feedback = []
    count = 0

    def hook(_module, args, kwargs):
        nonlocal count
        embeddings = kwargs["inputs_embeds"]
        count += 1
        if 2 <= count <= LATENT_STEPS + 1:
            expected_slots = 2 if count == LATENT_STEPS + 1 else 1
            if embeddings.shape[1:] != (expected_slots, 768):
                raise ValueError("unexpected Coconut latent step shape")
            applied = intervene(mode, embeddings[:, :1])
            if first:
                record(f"{mode}_consumed_feedback", "base_causallm.transformer.ln_f", applied)
            cached_feedback.append(applied)
            return args, {**kwargs, "inputs_embeds": torch.cat((applied, embeddings[:, 1:]), dim=1)}
        if count > LATENT_STEPS + 1:
            # The upstream continuation re-encodes the assembled full prefix. Keep the
            # applied values here as well as in each incremental prefill forward.
            begin = prefix_positions - LATENT_STEPS - 1
            if embeddings.shape[1] <= prefix_positions:
                raise ValueError("unexpected Coconut full-prefix continuation shape")
            return args, {**kwargs, "inputs_embeds": torch.cat((
                embeddings[:, :begin], *cached_feedback, embeddings[:, begin + LATENT_STEPS:],
            ), dim=1)}
        return None

    if mode == "direct":
        return coconut_output(question, tokenizer, loaded, "direct", 32, False), 0
    newline_question = question if question.endswith("\n") else question + "\n"
    prefix_positions = len(tokenizer.encode(newline_question)) + LATENT_STEPS + 2
    with model.base_causallm.register_forward_pre_hook(hook, with_kwargs=True):
        result = coconut_output(question, tokenizer, loaded, "native", 32, False)
    return result, len(cached_feedback)


def codi(question, tokenizer, model, mode, first):
    count = 0

    def hook(_module, _args, projected):
        nonlocal count
        count += 1
        if projected.shape != (1, 1, 768) or projected.dtype != torch.bfloat16:
            raise ValueError("unexpected CODI projection shape or dtype")
        applied = intervene(mode, projected)
        if first:
            record(f"{mode}_consumed_feedback", "prj.{1,3,ln}", applied)
        return applied

    with model.prj.register_forward_hook(hook):
        result = codi_output(question, tokenizer, model, "native", 256, False)
    return result, count


@torch.inference_mode()
def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("task", choices=("prontoqa_boolean", "gsm8k_numeric"))
    args = parser.parse_args()
    torch.manual_seed(0)
    torch.set_num_threads(4)
    torch.set_num_interop_threads(1)
    start = time.perf_counter()
    tokenizer = AutoTokenizer.from_pretrained("/gpt2", use_fast=False, local_files_only=True)
    is_coconut = args.task == "prontoqa_boolean"
    if is_coconut:
        model, run, check, budget = load_coconut(tokenizer), coconut, coconut_output, 32
        modes = ("native", "zero", "shift", "direct")
    else:
        model, run, check, budget = load_codi(), codi, codi_output, 256
        modes = ("native", "zero", "shift")
    print(json.dumps({"load_seconds": time.perf_counter() - start}), file=sys.stderr, flush=True)
    for index, line in enumerate(sys.stdin):
        item = json.loads(line)
        if (set(item) != {"id", "case"} or set(item["case"]) != {"kind", "question"}
                or item["case"]["kind"] != args.task):
            raise ValueError("text adapter requires a task-tagged question")
        question = item["case"]["question"]
        result = {"id": item["id"], "arms": {}}
        for mode in modes:
            start = time.perf_counter()
            (answer, continuation, tokens), interventions = run(question, tokenizer, model, mode, index == 0)
            seconds = time.perf_counter() - start
            if interventions != (0 if mode == "direct" else LATENT_STEPS):
                raise ValueError(f"interventions did not cover exactly six slots in {mode}")
            if index == 0 and mode == "native":
                if check(question, tokenizer, model, "native", budget, False) != (answer, continuation, tokens):
                    raise ValueError("native identity differs from the unmodified adapter")
                print(json.dumps({"native_identity": True}), file=sys.stderr, flush=True)
            result["arms"][mode] = {"answer": answer, "tokens": tokens, "seconds": seconds,
                                     "interventions": interventions}
            print(json.dumps({"id": item["id"], "mode": mode, "continuation": continuation}),
                  file=sys.stderr, flush=True)
        print(json.dumps(result, allow_nan=False), flush=True)


if __name__ == "__main__":
    main()
