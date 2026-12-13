"""Run published latent checkpoints using only the task's public case projection."""
import argparse
import json
import re
import sys
import time

import torch
from transformers import AutoModelForCausalLM, AutoTokenizer

from stage_trace import once, record

BOCOT, EOCOT, LATENT = "<|bocot|>", "<|eocot|>", "<|latent|>"
LATENT_STEPS = 6
NUMBER = re.compile(r"-?\d+\.?\d*")


def tensor(tokens):
    return torch.tensor([tokens], dtype=torch.long)


def next_output(model, tokens=None, *, embeddings=None, cache=None, hidden=False):
    return model(
        input_ids=tensor(tokens) if tokens is not None else None,
        inputs_embeds=embeddings,
        past_key_values=cache,
        use_cache=True,
        output_hidden_states=hidden,
    )


def greedy(model, output, eos, budget, vocab_cap=None):
    tokens = []
    for _ in range(budget):
        token = int(output.logits[0, -1, :vocab_cap].argmax())
        if token == eos:
            break
        tokens.append(token)
        output = next_output(model, [token], cache=output.past_key_values)
    return tokens


def load_coconut(tokenizer):
    from coconut import Coconut

    tokenizer.add_tokens([BOCOT, EOCOT, LATENT])
    start, end, latent = tokenizer.convert_tokens_to_ids([BOCOT, EOCOT, LATENT])
    base = AutoModelForCausalLM.from_pretrained("/gpt2", attn_implementation="eager")
    base.resize_token_embeddings(len(tokenizer), mean_resizing=False)
    model = Coconut(
        base_causallm=base,
        latent_token_id=latent,
        start_latent_id=start,
        end_latent_id=end,
        eos_token_id=tokenizer.eos_token_id,
        bocot_token_id=start,
        eocot_token_id=end,
    )
    state = torch.load("/weights", map_location="cpu", weights_only=True)
    duplicate = state.pop("embedding.weight")
    if not torch.equal(duplicate, state["base_causallm.transformer.wte.weight"]):
        raise ValueError("released Coconut embedding alias differs from the live embedding")
    model.load_state_dict(state)
    model.eval()
    return model, start, end, latent


def coconut_output(question, tokenizer, loaded, mode, budget, trace):
    model, start, end, latent = loaded
    question = question if question.endswith("\n") else question + "\n"
    prompt = tokenizer.encode(question)
    if mode in {"native", "direct"}:
        reasoning = [start, *([latent] * LATENT_STEPS)] if mode == "native" else []
        ids = tensor([*prompt, *reasoning, end])
        if trace:
            record("prompt_and_mode_token_ids", None, ids)
            once(model.get_embedding(), "prompt_and_mode_token_embedding", "base_causallm.transformer.wte")
            once(model.base_causallm, "initial_latent_feedback", "base_causallm.transformer.h.* and ln_f",
                 lambda output: output.hidden_states[-1][:, -1, :])
            # The first pass has the question; later one-token passes consume prior hidden vectors.
            def feedback(_module, _args, kwargs, output):
                embeddings = kwargs["inputs_embeds"]
                if embeddings.shape[1] == 1:
                    record("latent_feedback_step_input", "base_causallm.transformer.h.* and ln_f", embeddings)
                elif embeddings.shape[1] == 2 and output.hidden_states:
                    record("end_marker_answer_logits", "base_causallm.lm_head", output.logits[:, -1, :])
                    handle.remove()

            handle = model.base_causallm.register_forward_hook(feedback, with_kwargs=True)
        generated = model.generate(
            input_ids=ids,
            attention_mask=torch.ones_like(ids),
            mode="latent" if mode == "native" else "direct",
            max_new_tokens=budget,
        )
        tokens = generated[0, ids.shape[1]:].tolist()
    else:
        base = model.base_causallm
        output = next_output(base, [*prompt, start])
        zero = torch.zeros_like(base.get_input_embeddings()(tensor([latent])))
        for _ in range(LATENT_STEPS):
            output = next_output(base, embeddings=zero, cache=output.past_key_values)
        output = next_output(base, [end], cache=output.past_key_values)
        tokens = greedy(base, output, tokenizer.eos_token_id, budget)
    text = tokenizer.decode(tokens, skip_special_tokens=True)
    _, sep, final = text.rpartition("###")
    answer = {"true": True, "false": False}.get(final.strip().lower()) if sep else None
    return answer, text, len(tokens)


def load_codi():
    from model import CODI, ModelArguments, TrainingArguments
    from peft import LoraConfig, TaskType

    arguments = ModelArguments(model_name_or_path="/gpt2", train=False)
    settings = TrainingArguments(
        output_dir="/tmp/codi",
        use_cpu=True,
        bf16=True,
        num_latent=LATENT_STEPS,
        use_prj=True,
        prj_dim=768,
        remove_eos=True,
        report_to=[],
    )
    lora = LoraConfig(
        task_type=TaskType.CAUSAL_LM,
        r=128,
        lora_alpha=32,
        lora_dropout=0.1,
        target_modules=["c_attn", "c_proj", "c_fc"],
    )
    model = CODI(arguments, settings, lora)
    model.load_state_dict(torch.load("/weights", map_location="cpu", weights_only=True))
    model.codi.tie_weights()
    model.to(torch.bfloat16)
    model.eval()
    return model


def numeric_output(text):
    matches = NUMBER.findall(text.replace(",", ""))
    return float(matches[-1]) if matches else None


def codi_output(question, tokenizer, model, mode, budget, trace):
    question = question.strip().replace("  ", " ")
    prompt = tokenizer.encode(question)
    if trace:
        record("prompt_and_begin_token_ids", None, tensor([*prompt, model.bot_id]))
        base = model.codi.get_base_model()
        once(base.transformer.wte, "prompt_and_begin_token_embedding",
             "codi.base_model.model.transformer.wte")
        once(base.transformer.h[0].attn.c_attn, "first_block_qkv",
             "codi.base_model.model.transformer.h.0.attn.c_attn.{base_layer,lora_A,lora_B}")
    output = next_output(model.codi, [*prompt, model.bot_id], hidden=True)
    for _ in range(LATENT_STEPS):
        feedback = model.prj(output.hidden_states[-1][:, -1:, :])
        if trace:
            record("latent_feedback_hidden", "codi.base_model.model.transformer.h.* and ln_f",
                   output.hidden_states[-1][:, -1:, :])
            record("latent_feedback_projected", "prj.{1,3,ln}", feedback)
        if mode == "zero":
            feedback = torch.zeros_like(feedback)
        output = next_output(model.codi, embeddings=feedback, cache=output.past_key_values, hidden=True)
    output = next_output(model.codi, [model.eot_id], cache=output.past_key_values)
    if trace:
        record("end_marker_answer_logits", "codi.base_model.model.lm_head", output.logits[:, -1, :])
    tokens = greedy(model.codi, output, tokenizer.eos_token_id, budget, model.codi.config.vocab_size - 1)
    text = tokenizer.decode(tokens, skip_special_tokens=True)
    return numeric_output(text), text, len(tokens)


def base_output(question, tokenizer, model, task, budget):
    if task == "prontoqa_boolean":
        prompt = tokenizer.encode(question.rstrip() + "\nAnswer:")
        choices = [tokenizer.encode(label) for label in (" False", " True")]
        if any(len(choice) != 1 for choice in choices):
            raise ValueError("GPT-2 label control requires two single tokens")
        output = next_output(model, prompt)
        index = int(output.logits[0, -1, [choice[0] for choice in choices]].argmax())
        return bool(index), tokenizer.decode(choices[index]), 1

    prompt = tokenizer.encode(question.strip() + "\nThe answer is:")
    output = next_output(model, prompt)
    tokens = greedy(model, output, tokenizer.eos_token_id, budget)
    text = tokenizer.decode(tokens, skip_special_tokens=True)
    return numeric_output(text), text, len(tokens)


@torch.inference_mode()
def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("task", choices=("prontoqa_boolean", "gsm8k_numeric"))
    parser.add_argument("mode", choices=("native", "zero", "direct", "gpt2"))
    parser.add_argument("--max-new-tokens", required=True, type=int)
    parser.add_argument("--trace", action="store_true")
    args = parser.parse_args()
    if args.mode == "direct" and args.task != "prontoqa_boolean":
        parser.error("direct is a mode of the released multimode Coconut fit")
    if not 0 < args.max_new_tokens <= 256:
        parser.error("the token budget must be between 1 and 256")
    torch.manual_seed(0)
    torch.set_num_threads(4)
    torch.set_num_interop_threads(1)

    start = time.perf_counter()
    tokenizer = AutoTokenizer.from_pretrained("/gpt2", use_fast=False, local_files_only=True)
    if args.mode == "gpt2":
        model = AutoModelForCausalLM.from_pretrained("/gpt2", local_files_only=True).eval()
    elif args.task == "prontoqa_boolean":
        model = load_coconut(tokenizer)
    else:
        model = load_codi()
    print(json.dumps({"load_seconds": time.perf_counter() - start}), file=sys.stderr, flush=True)

    for index, line in enumerate(sys.stdin):
        trace = args.trace and args.mode == "native" and index == 0
        item = json.loads(line)
        if (set(item) != {"id", "case"} or set(item["case"]) != {"kind", "question"}
                or item["case"]["kind"] != args.task):
            raise ValueError("expected id and case.question only")
        question = item["case"]["question"]
        if not isinstance(question, str) or not question:
            raise ValueError("case.question must be nonempty text")
        start = time.perf_counter()
        if args.mode == "gpt2":
            value, text, count = base_output(question, tokenizer, model, args.task, args.max_new_tokens)
        elif args.task == "prontoqa_boolean":
            value, text, count = coconut_output(question, tokenizer, model, args.mode, args.max_new_tokens, trace)
        else:
            value, text, count = codi_output(question, tokenizer, model, args.mode, args.max_new_tokens, trace)
        kind = "boolean_answer" if args.task == "prontoqa_boolean" else "numeric_answer"
        print(json.dumps({"id": item["id"], "prediction": {"kind": kind, "answer": value}},
                         allow_nan=False), flush=True)
        print(json.dumps({"id": item["id"], "continuation": text, "tokens": count,
                          "inference_seconds": time.perf_counter() - start}),
              file=sys.stderr, flush=True)


if __name__ == "__main__":
    main()
