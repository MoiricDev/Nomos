"""Batch CODI's greedy decoding with left padding and active-cache selection."""
import json
import sys
import time

from infer_text import AutoTokenizer, LATENT_STEPS, codi_output, load_codi, numeric_output, torch
from text import codi

MODES = ("native", "zero", "shift")
CAP = 256


def select_cache(cache, indices):
    if hasattr(cache, "batch_select_indices"):
        cache.batch_select_indices(indices)
        return cache
    return tuple(tuple(tensor.index_select(0, indices) for tensor in layer) for layer in cache)


def batch_generate(model, tokenizer, questions):
    prompts = [tokenizer.encode(question.strip().replace("  ", " ")) + [model.bot_id] for question in questions]
    lengths = torch.tensor([len(prompt) for prompt in prompts for _ in MODES])
    width = int(lengths.max())
    ids = torch.tensor([[tokenizer.eos_token_id] * (width - len(prompt)) + prompt
                        for prompt in prompts for _ in MODES])
    columns = torch.arange(width).unsqueeze(0)
    mask = (columns >= (width - lengths).unsqueeze(1)).long()
    position_ids = (mask.cumsum(dim=1) - 1).clamp_min(0)
    output = model.codi(input_ids=ids, attention_mask=mask, position_ids=position_ids,
                        use_cache=True, output_hidden_states=True)
    intervention = torch.arange(len(ids)) % len(MODES)
    for _ in range(LATENT_STEPS):
        feedback = model.prj(output.hidden_states[-1][:, -1:, :])
        if feedback.shape != (len(ids), 1, 768) or feedback.dtype != torch.bfloat16:
            raise ValueError("unexpected batched latent feedback shape or dtype")
        feedback[intervention == 1] = 0
        feedback[intervention == 2] = feedback[intervention == 2].roll(137, dims=-1)
        output = model.codi(inputs_embeds=feedback, past_key_values=output.past_key_values,
                            attention_mask=torch.nn.functional.pad(mask, (0, 1), value=1),
                            position_ids=lengths.unsqueeze(1), use_cache=True, output_hidden_states=True)
        mask = torch.nn.functional.pad(mask, (0, 1), value=1)
        lengths += 1
    mask = torch.nn.functional.pad(mask, (0, 1), value=1)
    output = model.codi(input_ids=torch.full((len(ids), 1), model.eot_id), past_key_values=output.past_key_values,
                        attention_mask=mask, position_ids=lengths.unsqueeze(1), use_cache=True)
    lengths += 1
    active = list(range(len(ids)))
    tokens = [[] for _ in active]
    for step in range(CAP):
        logits = output.logits[:, -1, :model.codi.config.vocab_size - 1]
        chosen = logits.argmax(dim=1)
        keep = []
        for row, (index, token) in enumerate(zip(active, chosen.tolist(), strict=True)):
            if token != tokenizer.eos_token_id:
                tokens[index].append(token)
                keep.append(row)
        if not keep or step == CAP - 1:
            break
        if len(keep) != len(active):
            indices = torch.tensor(keep)
            cache = select_cache(output.past_key_values, indices)
            mask = mask.index_select(0, indices)
            lengths = lengths.index_select(0, indices)
            chosen = chosen.index_select(0, indices)
            active = [active[index] for index in keep]
        else:
            cache = output.past_key_values
        mask = torch.nn.functional.pad(mask, (0, 1), value=1)
        output = model.codi(input_ids=chosen.unsqueeze(1), past_key_values=cache, attention_mask=mask,
                            position_ids=lengths.unsqueeze(1), use_cache=True)
        lengths += 1
    return tokens


@torch.inference_mode()
def main():
    torch.manual_seed(0)
    torch.set_num_threads(4)
    torch.set_num_interop_threads(1)
    rows = [json.loads(line) for line in sys.stdin]
    if not 1 <= len(rows) <= 8 or any(set(row) != {"id", "case"} or set(row["case"]) != {"kind", "question"}
        or row["case"]["kind"] != "gsm8k_numeric" for row in rows):
        raise ValueError("expected one batch of up to eight questions")
    start = time.perf_counter()
    model = load_codi()
    tokenizer = AutoTokenizer.from_pretrained("/gpt2", use_fast=False, local_files_only=True)
    print(json.dumps({"load_seconds": time.perf_counter() - start}), file=sys.stderr, flush=True)
    questions = [row["case"]["question"] for row in rows]
    start = time.perf_counter()
    outputs = batch_generate(model, tokenizer, questions)
    elapsed = time.perf_counter() - start
    print(json.dumps({"batch_cases": len(rows), "batch_mode_count": len(MODES), "batch_wall_seconds": elapsed}),
          file=sys.stderr, flush=True)
    for index, row in enumerate(rows):
        result = {"id": row["id"], "arms": {}}
        for offset, mode in enumerate(MODES):
            tokens = outputs[index * len(MODES) + offset]
            continuation = tokenizer.decode(tokens, skip_special_tokens=True)
            answer = numeric_output(continuation)
            if row["id"] == "gsm8k_numeric-test-128":
                serial, count = codi(questions[index], tokenizer, model, mode, True)
                if count != LATENT_STEPS or serial != (answer, continuation, len(tokens)):
                    print(json.dumps({"batch_parity": False, "mode": mode, "serial": serial,
                                      "batch": [answer, continuation, len(tokens)]}), file=sys.stderr, flush=True)
                    raise ValueError("batched and serial CODI decode differ on the parity case")
                if mode == "native" and serial != codi_output(questions[index], tokenizer, model, "native", CAP, False):
                    raise ValueError("serial identity differs from the unmodified native adapter")
                print(json.dumps({"batch_parity": True, "mode": mode}), file=sys.stderr, flush=True)
            result["arms"][mode] = {"answer": answer, "tokens": len(tokens), "interventions": LATENT_STEPS,
                                     "seconds": elapsed / len(outputs)}
            print(json.dumps({"id": row["id"], "mode": mode, "continuation": continuation}),
                  file=sys.stderr, flush=True)
        print(json.dumps(result, allow_nan=False), flush=True)


if __name__ == "__main__":
    main()
