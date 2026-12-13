"""Run native LeWM on crossed logged PushT plans or encode held-back targets."""
import argparse
import json
import sys
import time

from infer_pusht import image_tensor, load, torch
from stage_trace import once, record


def rollout(model, history, plans):
    # The action for the newest observed/predicted frame occupies the final
    # position each time, matching JEPA.rollout's window over three tokens.
    history = history.expand(len(plans), -1, -1)
    first = model.predict(history, model.action_encoder(plans[:, :3]))[:, -1:]
    second_history = torch.cat((history[:, 1:], first), dim=1)
    second = model.predict(second_history, model.action_encoder(plans[:, 1:]))[:, -1:]
    return torch.cat((first, second), dim=1)


def predict(model, rows):
    n = len(rows)
    expected_fields = {"id", "history", "past_actions", "future_actions"}
    if any(set(row) != expected_fields or len(row["history"]) != 3 for row in rows):
        raise ValueError("expected history-only PushT cases with logged action blocks")
    future = torch.tensor([row["future_actions"] for row in rows], dtype=torch.float32)
    past = torch.tensor([row["past_actions"] for row in rows], dtype=torch.float32)
    if (future.shape != (n, 2, 10) or past.shape != (n, 2, 10)
            or not torch.isfinite(future).all() or not torch.isfinite(past).all()):
        raise ValueError("invalid action blocks in PushT cases")
    ids = [row["id"] for row in rows]
    if n != 24 or len(set(ids)) != n:
        raise ValueError("expected 24 distinct PushT cases")
    for index, row in enumerate(rows):
        start = time.perf_counter()
        pixels = torch.stack([image_tensor(value) for value in row["history"]]).unsqueeze(0)
        if index == 0:
            record("image_tensor", None, pixels)
            once(model.encoder, "vit_cls", "encoder", lambda output: output.last_hidden_state[:, 0, :])
            once(model.projector, "history_embedding", "projector")
            once(model.action_encoder, "plan_action_embedding", "action_encoder")
            once(model.predictor, "causal_predictor", "predictor")
            once(model.pred_proj, "predicted_embeddings", "pred_proj")
        history = model.encode({"pixels": pixels})["emb"]
        choices = torch.cat((future, future[index:index + 1].flip((1,)), torch.zeros_like(future[:1])))
        plans = torch.cat((past[index:index + 1].expand(len(choices), -1, -1), choices), dim=1)
        outcomes = rollout(model, history, plans)
        if outcomes.shape != (n + 2, 2, 192):
            raise ValueError("expected two 192-D forecasts for each PushT plan")
        if index == 0:
            # Use the published rollout as an independent alignment check on the two
            # native windows, allowing batch-size-specific floating point rounding.
            upstream = model.rollout({"pixels": pixels.unsqueeze(1)}, plans[index:index + 1].unsqueeze(0))
            torch.testing.assert_close(upstream["predicted_emb"][0, 0, -2:], outcomes[index],
                                       rtol=1e-4, atol=1e-5)
            print(json.dumps({"native_rollout_parity": True}), file=sys.stderr, flush=True)
        matched = {"native": outcomes[index], "cyclic_other": outcomes[(index + 1) % n],
                   "reverse": outcomes[n], "mean_actions": outcomes[n + 1],
                   "persistence": history[0, -1:].expand(2, -1)}
        yield {"id": row["id"], "controls": {name: tensor.tolist() for name, tensor in matched.items()},
               "candidate_ids": ids, "plans": outcomes[:n].tolist(), "seconds": time.perf_counter() - start}


def encode(model, rows):
    for row in rows:
        start = time.perf_counter()
        if set(row) != {"id", "targets"} or len(row["targets"]) != 2:
            raise ValueError("target encoder requires two target frames only")
        pixels = torch.stack([image_tensor(value) for value in row["targets"]]).unsqueeze(0)
        values = model.encode({"pixels": pixels})["emb"][0]
        if values.shape != (2, 192):
            raise ValueError("unexpected target embedding axes")
        yield {"id": row["id"], "targets": values.tolist(), "seconds": time.perf_counter() - start}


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
    rows = [json.loads(line) for line in sys.stdin]
    action = predict if args.mode == "predict" else encode
    for result in action(model, rows):
        print(json.dumps(result, allow_nan=False), flush=True)


if __name__ == "__main__":
    main()
