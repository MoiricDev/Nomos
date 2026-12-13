"""Run the frozen fits with native author learning and model definitions."""

import ast
import base64
from copy import deepcopy
from hashlib import sha256
import json
from pathlib import Path
import sys
from time import perf_counter

import numpy as np
import torch
from torch.nn import functional as F


def array(encoded, shape):
    return torch.from_numpy(np.frombuffer(base64.b64decode(encoded), dtype=np.uint8).copy().reshape(shape))


def packed(tensor):
    values = tensor.detach().contiguous()
    assert torch.isfinite(values).all()
    return base64.b64encode(values.numpy().astype("<f4").tobytes()).decode()


def model_digest(model):
    digest = sha256()
    for tensor in model.parameters():
        digest.update(tensor.detach().contiguous().numpy().tobytes())
    return digest.hexdigest()


def ep_definitions():
    source = Path("/sources/model_utils.py")
    definitions = ast.parse(source.read_text(), filename=str(source))
    selected = {"P_MLP", "copy", "my_sigmoid"}
    definitions.body = [node for node in definitions.body if getattr(node, "name", None) in selected]
    if {node.name for node in definitions.body} != selected:
        raise ValueError("source missed expected EP definitions")
    namespace = {"torch": torch, "F": F}
    exec(compile(definitions, str(source), "exec"), namespace)
    return namespace


def eqprop(data):
    definitions = ep_definitions()
    copy_neurons = definitions["copy"]
    train_x = array(data["train_x"], (1024, 784)).float() / 255
    train_y = array(data["train_y"], (1024,)).long()
    test_x = array(data["test_x"], (8, 784)).float() / 255
    neutral = torch.zeros(8, dtype=torch.long)
    criterion = torch.nn.MSELoss(reduction="none")
    torch.manual_seed(17)
    initial_model = definitions["P_MLP"]([784, 48, 10], definitions["my_sigmoid"])
    order_rng = torch.Generator().manual_seed(23)
    order = torch.cat([torch.randperm(1024, generator=order_rng) for _ in range(4)]).split(32)

    def predict(model, x, y, unroll=False):
        return model(x, y, model.init_neurons(x.shape[0], x.device), 20, check_thm=unroll, criterion=criterion)

    def loss(predicted, targets):
        return .5 * criterion(predicted, F.one_hot(targets, num_classes=10).float()).sum(dim=1).mean()

    def fit(model, centered):
        optimizer = torch.optim.SGD(
            [{"params": layer.parameters(), "lr": rate} for layer, rate in zip(model.synapses, (.01, .005))]
        )
        start = perf_counter()
        for positions in order:
            x = train_x[positions]
            y = train_y[positions]
            optimizer.zero_grad(set_to_none=True)
            state = predict(model, x, y, not centered)
            objective = loss(state[-1], y)
            if centered:
                plus = model(x, y, copy_neurons(state), 8, beta=.2, criterion=criterion)
                minus = model(x, y, copy_neurons(state), 8, beta=-.2, criterion=criterion)
                model.compute_syn_grads(x, y, copy_neurons(plus), copy_neurons(minus), (.2, -.2), criterion)
            else:
                objective.backward()
            assert torch.isfinite(objective)
            optimizer.step()
        return {"updates": len(order), "final_batch_loss": objective.item(), "fit_seconds": perf_counter() - start}

    arms = {}
    initial_hash = model_digest(initial_model)
    for name in ("initial", "centered", "backprop"):
        model = deepcopy(initial_model)
        assert model_digest(model) == initial_hash
        stats = {"updates": 0} if name == "initial" else fit(model, name == "centered")
        value = predict(model, test_x, neutral)[-1]
        arms[name] = {"held_out": packed(value), "parameters_sha256": model_digest(model), **stats}
    return {"runtime": torch.__version__, "initial_parameters_sha256": initial_hash, "arms": arms}


def bdh(data):
    sys.path.insert(0, "/sources")
    from bdh import BDH, BDHConfig

    train = array(data["train"], (-1,)).long()
    test_x = array(data["test"], (8, 64)).long()
    rng = torch.Generator().manual_seed(1337)
    torch.manual_seed(1337)
    config = BDHConfig(n_layer=2, n_embd=32, n_head=2, mlp_internal_dim_multiplier=8)
    model = BDH(config)
    counts = torch.ones((256, 256), dtype=torch.float64) / 256
    optimizer = torch.optim.AdamW(model.parameters(), lr=.001, weight_decay=.1)
    model.eval()
    with torch.no_grad():
        initial, _ = model(test_x)
        initial_hash = model_digest(model)
    model.train()
    starts = torch.randint(train.shape[0] - 48, (80, 4), generator=rng)
    offsets = torch.arange(48)
    started = perf_counter()
    for batch in starts:
        positions = batch.unsqueeze(1) + offsets
        x, y = train[positions], train[positions + 1]
        optimizer.zero_grad(set_to_none=True)
        _, objective = model(x, y)
        assert torch.isfinite(objective)
        objective.backward()
        optimizer.step()
        counts += torch.bincount((x * 256 + y).flatten(), minlength=256 * 256).reshape(256, 256)
    fit_seconds = perf_counter() - started
    model.eval()
    with torch.no_grad():
        fitted, _ = model(test_x)
        changed = test_x.clone()
        changed[0, -1] = (changed[0, -1] + 1) % 256
        modified, _ = model(changed)
    return {
        "runtime": torch.__version__,
        "starts": starts.tolist(),
        "training_token_targets": starts.numel() * 48,
        "fit_seconds": fit_seconds,
        "final_batch_loss": objective.item(),
        "initial_parameters_sha256": initial_hash,
        "fitted_parameters_sha256": model_digest(model),
        "parameter_count": sum(p.numel() for p in model.parameters()),
        "causal_source_perturbation_max_abs_error": (fitted[0, :-1] - modified[0, :-1]).abs().max().item(),
        "arms": {
            "initial": packed(initial),
            "fitted": packed(fitted),
            "bigram": packed(counts[test_x].log()),
        },
    }


def main():
    torch.set_num_threads(2)
    torch.set_num_interop_threads(1)
    torch.use_deterministic_algorithms(True)
    mode = sys.argv[1]
    runs = {"eqprop": eqprop, "bdh": bdh}
    print(json.dumps(runs[mode](json.load(sys.stdin)), allow_nan=False))


if __name__ == "__main__":
    main()
