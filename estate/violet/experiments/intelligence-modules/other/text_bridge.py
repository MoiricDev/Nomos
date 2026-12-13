"""Fixed-prefix causal likelihood under a local pretrained release."""

from argparse import ArgumentParser
from itertools import islice
import json
from os import sched_getaffinity
import sys
from time import monotonic_ns, process_time_ns


BYTE_LIMITS = (128, 512, 2048)
POSITION_CAP = 1024
MAX_BATCH_SIZE = 4
PADDED_POSITION_CAP = MAX_BATCH_SIZE * POSITION_CAP
FORWARD_CALLS_FIELD = "forward_calls"


def token_groups(prefixes):
    """Partition consecutive same-tier prefixes with at most 25% extra positions."""
    start = 0
    longest = 0
    total = 0
    for index, (token_ids, _) in enumerate(prefixes):
        length = len(token_ids)
        padded = max(longest, length) * (index - start + 1)
        if padded > PADDED_POSITION_CAP or 4 * padded > 5 * (total + length):
            yield start, prefixes[start:index], longest
            start, longest, total = index, 0, 0
        longest = max(longest, length)
        total += length
    if prefixes:
        yield start, prefixes[start:], longest


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("kind", choices=("gpt2", "mamba-130m"))
    parser.add_argument("weights")
    parser.add_argument("--batch-size", type=int, choices=range(1, MAX_BATCH_SIZE + 1), default=1)
    parser.add_argument("--record-forward-calls", action="store_true")
    args = parser.parse_args()

    import torch
    from transformers import AutoModelForCausalLM, AutoTokenizer, __version__ as transformers_version

    torch.set_num_threads(6)
    torch.set_num_interop_threads(1)
    config = {"attn_implementation": "eager"} if args.kind == "gpt2" else {"use_mambapy": False}
    model = AutoModelForCausalLM.from_pretrained(
        args.weights, torch_dtype=torch.float32, local_files_only=True,
        trust_remote_code=False, **config,
    ).eval()
    tokenizer = AutoTokenizer.from_pretrained(
        args.weights, local_files_only=True, trust_remote_code=False,
    )
    bos = model.config.bos_token_id

    def prefix(raw, byte_limit):
        text = raw[:byte_limit].decode("utf-8", errors="ignore")
        token_ids = tokenizer.encode(text, add_special_tokens=False)
        if tokenizer.decode(token_ids, clean_up_tokenization_spaces=False) != text:
            raise ValueError("model tokenizer did not round trip this UTF-8 prefix")
        if not 1 <= len(token_ids) <= POSITION_CAP:
            raise ValueError("text exceeds the common token-position cap")
        return token_ids, len(text.encode("utf-8"))

    def measure(group, positions, byte_limit, first_case):
        # Eager causal attention and the forward-only selective scan preserve
        # the real prefix. Right padding leaves its BOS and positions intact.
        teacher = torch.tensor(
            [[bos, *tokens[:-1], *([bos] * (positions - len(tokens)))] for tokens, _ in group],
            dtype=torch.long,
        )
        cpu_start = process_time_ns()
        wall_start = monotonic_ns()
        logits = model(input_ids=teacher, use_cache=False).logits
        forward_ns = monotonic_ns() - wall_start
        cpu_ns = process_time_ns() - cpu_start
        if args.record_forward_calls:
            forward_calls.append({
                "byte_limit": byte_limit, "first_case_index": first_case,
                "rows": len(group), "positions": positions,
                "wall_ns": forward_ns, "process_cpu_ns": cpu_ns,
            })
        scores = []
        for index, (token_ids, byte_count) in enumerate(group):
            targets = torch.tensor(token_ids, dtype=torch.long)
            token_nll = torch.nn.functional.cross_entropy(
                logits[index, :len(token_ids)], targets, reduction="none",
            )
            scores.append({
                "byte_limit": byte_limit,
                "bytes": byte_count,
                "tokens": len(token_ids),
                "nll_nats": token_nll.sum(dtype=torch.float64).item(),
                "forward_ns": forward_ns,
            })
        return scores

    forward_calls = []
    first_case = 0
    with torch.inference_mode():
        model(input_ids=torch.tensor([[bos] * 32]), use_cache=False)
        while window := [json.loads(line) for line in islice(sys.stdin, args.batch_size)]:
            raw_texts = [row["case"]["text"].encode("utf-8") for row in window]
            measurements = [[] for _ in window]
            for byte_limit in BYTE_LIMITS:
                prefixes = [prefix(raw, byte_limit) for raw in raw_texts]
                for offset, group, positions in token_groups(prefixes):
                    scores = measure(group, positions, byte_limit, first_case + offset)
                    for index, score in enumerate(scores, offset):
                        measurements[index].append(score)
            for row, scores in zip(window, measurements, strict=True):
                print(json.dumps({"id": row["id"], "prediction": {
                    "kind": "text_likelihood_profile", "measurements": scores,
                }}, allow_nan=False), flush=True)
            first_case += len(window)
    if args.record_forward_calls:
        readback = {
            "torch_version": torch.__version__, "transformers_version": transformers_version,
            "threads": torch.get_num_threads(), "inter_op_threads": torch.get_num_interop_threads(),
            "cpu_affinity": sorted(sched_getaffinity(0)),
        }
        print(json.dumps({FORWARD_CALLS_FIELD: forward_calls, "runtime_readback": readback},
                         allow_nan=False), flush=True)


if __name__ == "__main__":
    main()
