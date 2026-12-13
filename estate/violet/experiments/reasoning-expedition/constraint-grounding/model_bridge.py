"""Run bounded greedy text completions in the offline Unicode experiment sandbox."""
import json
import sys
from hashlib import sha256
from time import monotonic_ns

import torch
from transformers import AutoModelForCausalLM, AutoTokenizer

BATCH = 4
PROMPT_TOKENS = 1536
OUTPUT_TOKENS = 64


@torch.inference_mode()
def main():
    torch.set_num_threads(6)
    torch.set_num_interop_threads(1)
    torch.use_deterministic_algorithms(True)
    start = monotonic_ns()
    tokenizer = AutoTokenizer.from_pretrained("/checkpoint", local_files_only=True, padding_side="left")
    model = AutoModelForCausalLM.from_pretrained(
        "/checkpoint", torch_dtype=torch.float32, local_files_only=True,
        attn_implementation="sdpa", use_safetensors=True,
    ).eval()
    if (model.config.hidden_size, model.config.num_hidden_layers) != (1536, 28):
        raise ValueError("expected the pinned Qwen2.5-1.5B-Instruct architecture")
    requests = list(map(json.loads, sys.stdin))
    if not 1 <= len(requests) <= 48:
        raise ValueError("request count outside the bounded stage")
    eos = model.generation_config.eos_token_id
    stops = list(eos if isinstance(eos, list) else [eos])
    newline = tokenizer.encode("\n", add_special_tokens=False)
    if len(newline) != 1 or stops[0] is None:
        raise ValueError("unexpected generation stop vocabulary")
    stops += newline
    print(json.dumps({"load_ns": monotonic_ns()-start, "torch": torch.__version__, "batch": BATCH,
                      "precision": "float32", "threads": torch.get_num_threads(),
                      "context_cap": PROMPT_TOKENS, "completion_cap": OUTPUT_TOKENS}), flush=True)
    for offset in range(0, len(requests), BATCH):
        batch = requests[offset:offset+BATCH]
        chat = [tokenizer.apply_chat_template([{"role":"user","content": row["prompt"]}],
                                               tokenize=False, add_generation_prompt=True) for row in batch]
        inputs = tokenizer(chat, add_special_tokens=False, return_tensors="pt", padding=True)
        width = inputs.input_ids.shape[1]
        if not 0 < width <= PROMPT_TOKENS:
            raise ValueError("prompt exceeds the frozen token budget")
        start = monotonic_ns()
        generated = model.generate(**inputs, do_sample=False, max_new_tokens=OUTPUT_TOKENS,
                                   eos_token_id=stops, pad_token_id=tokenizer.pad_token_id,
                                   use_cache=True, return_dict_in_generate=False)
        wall = monotonic_ns()-start
        for item, mask, tokens in zip(batch, inputs.attention_mask, generated[:, width:], strict=True):
            ids = tokens.tolist()
            length = next((i for i, token in enumerate(ids) if token in stops), len(ids))
            print(json.dumps({"id": item["id"], "prompt_sha256": sha256(item["prompt"].encode()).hexdigest(),
                              "text": tokenizer.decode(ids[:length], skip_special_tokens=True),
                              "input_tokens": int(mask.sum()), "output_tokens": length,
                              "stopped": length < len(ids), "batch_wall_ns": wall}), flush=True)


if __name__ == "__main__":
    main()
