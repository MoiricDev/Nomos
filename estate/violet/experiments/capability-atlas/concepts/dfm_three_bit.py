#!/usr/bin/env python3
"""Exact three-bit oracle DFM qualification, using rational arithmetic."""
from fractions import Fraction as F
from itertools import product
import json
from pathlib import Path
import sys

TARGETS = {
    "independent": [F(1, 8)] * 8,
    "parity_tilt": [F(x, 20) for x in (4, 1, 1, 4, 1, 4, 4, 1)],
    "three_way_tilt": [F(x, 10) for x in (2, 1, 1, 1, 1, 1, 1, 2)],
}
SCHEDULES = (1, 2, 4, 8, 16)
BITS = tuple(product((0, 1), repeat=3))
STATES = tuple(product((0, 1, None), repeat=3))


def posterior(law, context, coordinate):
    denom = sum(p for bits, p in zip(BITS, law)
                if all(v is None or bits[i] == v for i, v in enumerate(context)))
    return tuple(
        sum(p for bits, p in zip(BITS, law)
            if all(v is None or bits[i] == v for i, v in enumerate(context))
            and bits[coordinate] == value) / denom
        for value in (0, 1)
    )


def subset_step(mass, law, reveal):
    """Enumerate reveal subsets, then condition each new coordinate on old state."""
    out = {state: F(0) for state in STATES}
    for old, old_mass in mass.items():
        masked = [i for i, value in enumerate(old) if value is None]
        for flags in product((False, True), repeat=len(masked)):
            chosen = {i for i, flag in zip(masked, flags) if flag}
            chance = (reveal ** len(chosen)
                      * (1 - reveal) ** (len(masked) - len(chosen)))
            revealed = sorted(chosen)
            for values in product((0, 1), repeat=len(revealed)):
                new = list(old)
                p = old_mass * chance
                for i, value in zip(revealed, values):
                    p *= posterior(law, old, i)[value]
                    new[i] = value
                out[tuple(new)] += p
    return out


def kernel_step(mass, law, reveal):
    """Build each coordinate kernel and apply their product to every old state."""
    out = {state: F(0) for state in STATES}
    for old, old_mass in mass.items():
        options = []
        for i, value in enumerate(old):
            if value is not None:
                options.append(((value, F(1)),))
            else:
                q0, q1 = posterior(law, old, i)
                options.append(((None, 1 - reveal), (0, reveal * q0), (1, reveal * q1)))
        for chosen in product(*options):
            new = tuple(item[0] for item in chosen)
            p = old_mass
            for _, probability in chosen:
                p *= probability
            out[new] += p
    return out


def tv(a, b):
    return sum(abs(x - y) for x, y in zip(a, b)) / 2


def run_case(name, target, steps):
    target_sum = sum(target)
    assert target_sum == 1 and all(x > 0 for x in target)
    a = {state: F(0) for state in STATES}
    b = {state: F(0) for state in STATES}
    a[(None, None, None)] = b[(None, None, None)] = F(1)
    mass_checks = []
    for step in range(steps):
        hazard = F(1, steps - step)
        a = subset_step(a, target, hazard)
        b = kernel_step(b, target, hazard)
        assert a == b, f"two enumerators differ: {name} steps={steps} step={step+1}"
        assert sum(a.values()) == 1, f"mass not conserved: {name} step={step+1}"
        mass_checks.append({"step": step + 1, "mass": str(sum(a.values())),
                            "reachable_states": sum(p != 0 for p in a.values())})
    endpoint = [a[bits] for bits in BITS]
    assert all(a[tuple(bits)] == 0 for bits in STATES if None in bits)
    marginals = [sum(p for bits, p in zip(BITS, target) if bits[i] == 1)
                 for i in range(3)]
    product_marginals = [
        __import__("functools").reduce(
            lambda x, pair: x * (marginals[pair[0]] if pair[1] else 1 - marginals[pair[0]]),
            enumerate(bits), F(1))
        for bits in BITS
    ]
    return {
        "target": [str(x) for x in target],
        "steps": steps,
        "endpoint": [str(x) for x in endpoint],
        "tv_to_target": str(tv(endpoint, target)),
        "tv_to_product_marginals": str(tv(endpoint, product_marginals)),
        "product_marginals": [str(x) for x in product_marginals],
        "mass_checks": mass_checks,
        "enumerators_agree_exactly": True,
        "terminal_masks": 0,
    }


def main():
    outpath = Path(sys.argv[1])
    results = {name: [run_case(name, law, steps) for steps in SCHEDULES]
               for name, law in TARGETS.items()}
    report = {
        "schema": 1,
        "evaluation": "dfm-three-bit-oracle-exact",
        "interpretation": "analytical control only; no learned denoiser or weights",
        "state_count": len(STATES),
        "target_count": len(TARGETS),
        "schedule_steps": SCHEDULES,
        "cases": results,
        "checks": {
            "independent_target_exact_all_schedules": all(
                item["tv_to_target"] == "0" for item in results["independent"]),
            "all_exact_enumerators_agree": all(
                item["enumerators_agree_exactly"]
                for suite in results.values() for item in suite),
            "mass_one_each_step": all(
                all(frame["mass"] == "1" for frame in item["mass_checks"])
                for suite in results.values() for item in suite),
            "all_terminal_masks_absent": all(
                item["terminal_masks"] == 0
                for suite in results.values() for item in suite),
        },
    }
    assert all(report["checks"].values())
    outpath.parent.mkdir(parents=True, exist_ok=True)
    outpath.write_text(json.dumps(report, indent=2) + "\n")
    print(json.dumps({"output": str(outpath), "checks": report["checks"],
                      "case_count": sum(map(len, results.values()))}, indent=2))


if __name__ == "__main__":
    main()
