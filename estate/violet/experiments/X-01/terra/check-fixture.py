#!/usr/bin/env python3
"""Check frozen X-01 numbers from exact rational arithmetic, optionally against a CPU output."""
import argparse
import json
from fractions import Fraction as F
from pathlib import Path


def as_fraction(value):
    return F(str(value))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--reference', type=Path, help='optional reference.json produced by the Rust CPU oracle')
    args = parser.parse_args()
    fixture_path = Path(__file__).resolve().parents[1] / 'fixture/affine-fp32-v1.json'
    fixture = json.loads(fixture_path.read_text())
    x = [[as_fraction(v) for v in row] for row in fixture['inputs']]
    w = [[as_fraction(v) for v in row] for row in fixture['weights']]
    y = [[as_fraction(v) for v in row] for row in fixture['targets']]
    rate = as_fraction(fixture['learning_rate'])
    assert (fixture['batch'], fixture['rows'], fixture['cols']) == (2, 3, 2)
    prediction = [[sum(x[i][k] * w[k][j] for k in range(3)) for j in range(2)] for i in range(2)]
    residual = [[prediction[i][j] - y[i][j] for j in range(2)] for i in range(2)]
    loss = sum(value * value for row in residual for value in row) / 4
    gradient = [[sum(x[i][k] * residual[i][j] for i in range(2)) / 2 for j in range(2)] for k in range(3)]
    update = [[w[k][j] - rate * gradient[k][j] for j in range(2)] for k in range(3)]
    expected = {'forward': prediction, 'loss': loss, 'gradient': gradient, 'updated_weights': update}
    for name, value in expected.items():
        actual = fixture[name]
        if isinstance(value, list):
            actual = [[as_fraction(v) for v in row] for row in actual]
        else:
            actual = as_fraction(actual)
        assert actual == value, name
    if args.reference:
        reference = json.loads(args.reference.read_text())
        for name, value in expected.items():
            if isinstance(value, list):
                value = [v for row in value for v in row]
                actual = [as_fraction(v) for v in reference[name]]
            else:
                actual = as_fraction(reference[name])
            assert actual == value, name
    print('Exact rational fixture and supplied reference agree.' if args.reference else 'Exact rational fixture agrees.')


if __name__ == '__main__':
    main()
