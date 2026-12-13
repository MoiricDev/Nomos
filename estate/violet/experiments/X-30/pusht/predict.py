"""Rank a fixed bank of four legal PushT branches with the released LeWM."""
import json
import sys
import time

from infer_pusht import image_tensor, load, torch
from world import rollout as historical_rollout


def forecast(model, case, parity=False):
    if set(case) != {"id", "history", "goal", "past_actions", "plans"} or len(case["history"]) != 3:
        raise ValueError("expected candidate history, goal, and plans only")
    pixels = torch.stack([image_tensor(frame) for frame in case["history"]]).unsqueeze(0)
    goal = image_tensor(case["goal"]).unsqueeze(0).unsqueeze(0)
    past = torch.tensor(case["past_actions"], dtype=torch.float32)
    actions = torch.tensor(case["plans"], dtype=torch.float32)
    if past.shape != (2, 10) or actions.shape != (4, 8, 10):
        raise ValueError("unexpected action shape")
    if not torch.isfinite(past).all() or not torch.isfinite(actions).all():
        raise ValueError("nonfinite action")
    plan = torch.cat((past.unsqueeze(0).expand(4, -1, -1), actions), dim=1)
    forecasts = model.rollout({"pixels": pixels.unsqueeze(1)}, plan.unsqueeze(0))["predicted_emb"]
    if forecasts.shape != (1, 4, 11, 192) or not torch.isfinite(forecasts).all():
        raise ValueError("released rollout did not return eight finite latent forecasts")
    if parity:
        initial = model.encode({"pixels": pixels})["emb"]
        previous = historical_rollout(model, initial, plan[:, :4])
        torch.testing.assert_close(forecasts[0, :, 3:5], previous, rtol=1e-4, atol=1e-5)
        print(json.dumps({"native_horizon_two_parity": True}), file=sys.stderr, flush=True)
    target = model.encode({"pixels": goal})["emb"][0, -1]
    terminal = forecasts[0, :, -1]
    costs = torch.square(terminal - target).mean(dim=-1)
    if costs.shape != (4,) or not torch.isfinite(costs).all():
        raise ValueError("nonfinite goal comparison")
    return terminal, forecasts[0, 0, 2], costs


def predict(model, case, parity=False):
    return forecast(model, case, parity)[2].tolist()


@torch.inference_mode()
def main():
    torch.manual_seed(0)
    torch.set_num_threads(4)
    torch.set_num_interop_threads(1)
    start = time.perf_counter()
    model = load()
    print(json.dumps({"load_seconds": time.perf_counter() - start}), file=sys.stderr, flush=True)
    for index, line in enumerate(sys.stdin):
        row = json.loads(line)
        start = time.perf_counter()
        costs = predict(model, row, parity=index == 0)
        print(json.dumps({"id": row["id"], "costs": costs, "seconds": time.perf_counter() - start},
                         sort_keys=True, allow_nan=False), flush=True)


if __name__ == "__main__":
    main()
