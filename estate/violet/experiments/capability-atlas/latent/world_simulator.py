"""Forecast the fixed PushT-v1 action bank or encode its simulated goals."""
import argparse
import json
import sys
import time

from infer_pusht import image_tensor, load, torch
from world import rollout


def process(model, row, mode):
    if mode == "encode":
        if set(row) != {"id", "targets"} or len(row["targets"]) != 8:
            raise ValueError("expected eight simulated outcomes, without history")
        targets = [model.encode({"pixels": torch.stack([image_tensor(x) for x in outcomes]).unsqueeze(0)})["emb"][0]
                   for outcomes in row["targets"]]
        if any(value.shape != (2, 192) for value in targets):
            raise ValueError("expected two encoded futures per simulator branch")
        return {"targets": [value.tolist() for value in targets]}
    if set(row) != {"id", "history", "past_actions", "plans"} or len(row["history"]) != 3:
        raise ValueError("expected three simulator frames and public action plans")
    pixels = torch.stack([image_tensor(x) for x in row["history"]]).unsqueeze(0)
    history = model.encode({"pixels": pixels})["emb"]
    past = torch.tensor(row["past_actions"], dtype=torch.float32)
    future = torch.tensor(row["plans"], dtype=torch.float32)
    if past.shape != (2, 10) or future.shape != (8, 2, 10):
        raise ValueError("unexpected action plan axes")
    plans = torch.cat((past.unsqueeze(0).expand(8, -1, -1), future), dim=1)
    if not torch.isfinite(plans).all():
        raise ValueError("nonfinite normalized action")
    forecast = rollout(model, history, plans)
    if forecast.shape != (8, 2, 192):
        raise ValueError("unexpected axes in simulator forecast")
    return {"plans": forecast.tolist(), "persistence": history[0, -1:].expand(2, -1).tolist()}


@torch.inference_mode()
def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("predict", "encode"))
    args = parser.parse_args()
    torch.manual_seed(0)
    torch.set_num_threads(4)
    torch.set_num_interop_threads(1)
    start = time.perf_counter()
    model = load()
    print(json.dumps({"load_seconds": time.perf_counter() - start}), file=sys.stderr, flush=True)
    for line in sys.stdin:
        row = json.loads(line)
        start = time.perf_counter()
        result = process(model, row, args.mode)
        print(json.dumps({"id": row["id"], **result, "seconds": time.perf_counter() - start},
                         allow_nan=False), flush=True)


if __name__ == "__main__":
    main()
