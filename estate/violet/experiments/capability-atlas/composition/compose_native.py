"""Expose HRM's intermediate native grids and rank them with EBR."""
import json
import math
import sys
from time import perf_counter

import torch

import native as baseline


@torch.inference_mode()
def refine(rows):
    from models.hrm.hrm_act_v1 import HierarchicalReasoningModel_ACTV1

    state = baseline.raw_checkpoint()
    if "state_dict" in state:
        state = state["state_dict"]
    state = {name.removeprefix("_orig_mod.").removeprefix("model."): value
             for name, value in state.items()}
    model = HierarchicalReasoningModel_ACTV1(baseline.config_recursive(state, "maze_hard", 4)).eval()
    model.load_state_dict(state, strict=True)
    for case_id, board in rows:
        batch = {"inputs": torch.tensor([[int(token) for token in board]], dtype=torch.int32),
                 "puzzle_identifiers": torch.tensor([0], dtype=torch.int32)}
        carry = model.initial_carry(batch)
        grids = []
        for step in range(1, 5):
            carry, output = model(carry, batch)
            if carry.steps.tolist() != [step]:
                raise ValueError("unexpected HRM carry step")
            labels = output["logits"].argmax(-1)[0].tolist()
            grids.append("".join(map(str, labels)))
        print(case_id, *grids, sep="\t")


@torch.no_grad()
def rank(rows):
    model, config, applied = baseline.configure_ebr("maze_hard")
    inner = model.model.inner
    torch.manual_seed(config.seed)
    for case_id, board, *grids in rows:
        labels = torch.tensor([[int(token) for token in grid] for grid in grids])
        inputs = torch.tensor([[int(token) for token in board]], dtype=torch.int32)
        template = inner.empty_carry(1, device=torch.device("cpu")).z
        common = inner.fresh_states(template.shape, template).repeat((4, 1, 1))
        state = inner.level.normalize_descent_state(
            inner.noisy_solution_init(common, labels, torch.ones(4))
        )
        if not torch.equal(inner.decode(state).argmax(-1), labels):
            raise ValueError(f"native EBR candidate mapping failed to round-trip: {case_id}")
        conditioned = inner.input_embeddings(inputs).repeat((4, 1, 1))
        energies = inner.level.energy(state, conditioned, inner.cos_sin()).float().reshape(4, -1).sum(1)
        scores = energies.tolist()
        if not all(map(math.isfinite, scores)):
            raise ValueError(f"non-finite EBR energy: {case_id}")
        print(case_id, *scores, sep="\t")
    print(json.dumps({"checkpoint_seed": config.seed, "ema_tensors": applied,
                      "decoder_round_trip_tokens": 900 * 4 * len(rows)}), file=sys.stderr)


if __name__ == "__main__":
    torch.set_num_threads(1)
    torch.set_num_interop_threads(1)
    torch.manual_seed(0)
    start = perf_counter()
    mode = sys.argv[1]
    rows = [line.rstrip("\n").split("\t") for line in sys.stdin]
    {"hrm": refine, "ebr": rank}[mode](rows)
    print(json.dumps({"engine": mode, "cases": len(rows), "torch": torch.__version__,
                      "elapsed_seconds": perf_counter() - start}), file=sys.stderr)
