"""Emit separate 192-value PushT forecasts and observed endpoint encodings."""

import argparse
import json
import sys

from infer_pusht import image_tensor, load, torch
from predict import forecast


def endpoint_embeddings(model, case):
    if set(case) != {"id", "native", "block_only", "goal"}:
        raise ValueError("endpoint encoder accepts only independent images")
    if len(case["native"]) != 4 or len(case["block_only"]) != 4:
        raise ValueError("expected four observations per render style")
    goal = image_tensor(case["goal"]).unsqueeze(0).unsqueeze(0)
    target = model.encode({"pixels": goal})["emb"][0, -1]
    output = []
    for view in ("native", "block_only"):
        pixels = torch.stack([image_tensor(image) for image in case[view]]).unsqueeze(0)
        observed = model.encode({"pixels": pixels})["emb"][0]
        costs = torch.square(observed - target).mean(dim=-1)
        output.extend([*observed.flatten().tolist(), *costs.tolist()])
    return output


@torch.inference_mode()
def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("forecast", "endpoints"))
    args = parser.parse_args()
    torch.manual_seed(0)
    torch.set_num_threads(4)
    torch.set_num_interop_threads(1)
    model = load()
    for index, line in enumerate(sys.stdin):
        case = json.loads(line)
        identifier = case["id"]
        if not isinstance(identifier, str) or not identifier or any(c.isspace() for c in identifier):
            raise ValueError("invalid scene ID")
        if args.mode == "forecast":
            predicted, last_seen, costs = forecast(model, case, parity=index == 0)
            values = [*predicted.flatten().tolist(), *last_seen.tolist(), *costs.tolist()]
        else:
            values = endpoint_embeddings(model, case)
        print(identifier, *values, sep="\t", flush=True)


if __name__ == "__main__":
    main()
