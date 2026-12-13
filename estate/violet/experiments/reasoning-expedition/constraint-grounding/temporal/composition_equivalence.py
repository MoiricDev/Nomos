"""Verify full temporal equivalence of already sealed warehouse drafts."""

from argparse import ArgumentParser
from functools import cache
from hashlib import sha256
from importlib.util import module_from_spec, spec_from_file_location
import json
from pathlib import Path

import buddy
import spot

REFERENCE_PARSER = "4fa7408e63230488d4afc7f6554e1d9e5c9106a6c9edd903900f48d897531cc1"
WAREHOUSE = "5d03afef8441ac35464300d140d3985e852e7e098c5fa36888daa031abca786e"
UNARY = {"not": "!", "next": "X", "finally": "F", "globally": "G"}
BINARY = {"and": "&", "or": "|", "implies": "->", "double_implies": "<->", "until": "U"}


def verify(path, expected):
    blob = path.read_bytes()
    if sha256(blob).hexdigest() != expected:
        raise ValueError(f"unexpected input digest: {path.name}")
    return blob


def reference_parser(path):
    verify(path, REFERENCE_PARSER)
    spec = spec_from_file_location("reference_ltl", path)
    module = module_from_spec(spec)
    spec.loader.exec_module(module)
    return module.parse_cached


def ground(node, bindings):
    op, *args = node
    if op == "atom":
        return op, bindings[args[0]]
    return op, *(ground(arg, bindings) for arg in args)


def render(node, names):
    op, left, *rest = node
    if op == "atom":
        return names[left]
    lhs = render(left, names)
    if not rest:
        return f"({UNARY[op]} {lhs})"
    return f"({lhs} {BINARY[op]} {render(rest[0], names)})"


def evaluate(node, states, loop):
    count = len(states)
    successors = (*range(1, count), loop)

    def fixed(update, seed):
        current = (seed,) * count
        for _ in range(count + 1):
            next_values = tuple(update(current, i, successor) for i, successor in enumerate(successors))
            if current == next_values:
                return current
            current = next_values
        raise ValueError("monotone cycle did not reach a fixed point")

    @cache
    def values(node):
        op, left, *rest = node
        if op == "atom":
            return tuple(left in state for state in states)
        a = values(left)
        match op:
            case "not":
                return tuple(not x for x in a)
            case "next":
                return tuple(a[i] for i in successors)
            case "globally":
                return fixed(lambda prior, i, j: a[i] and prior[j], True)
            case "finally":
                return fixed(lambda prior, i, j: a[i] or prior[j], False)
        b = values(rest[0])
        match op:
            case "and":
                return tuple(x and y for x, y in zip(a, b))
            case "or":
                return tuple(x or y for x, y in zip(a, b))
            case "implies":
                return tuple(not x or y for x, y in zip(a, b))
            case "double_implies":
                return tuple(x == y for x, y in zip(a, b))
            case "until":
                return fixed(lambda prior, i, j: b[i] or (a[i] and prior[j]), False)
        raise ValueError(f"unknown temporal operator: {op}")

    return int(values(node)[0])


def assigned_states(automaton, word, atoms, names):
    active = {str(proposition) for proposition in automaton.ap()}
    dictionary = automaton.get_dict()
    assigned = tuple((atom, dictionary.varnum(spot.formula.ap(names[atom])))
                     for atom in atoms if names[atom] in active)
    states = []
    labels = list(word.prefix) + list(word.cycle)
    for label in labels:
        state = []
        available = label
        for atom, index in assigned:
            with_false = available & buddy.bdd_nithvar(index)
            if with_false != buddy.bddfalse:
                available = with_false
            else:
                available &= buddy.bdd_ithvar(index)
                state.append(atom)
        if available == buddy.bddfalse:
            raise ValueError("Spot witness contains an impossible transition")
        states.append(state)
    return states


def compare(reference, proposal, atoms):
    names = {atom: f"a{i}" for i, atom in enumerate(sorted(atoms))}
    lf, rf = render(reference, names), render(proposal, names)
    result = {"reference": lf, "proposal": rf, "atoms": names}
    if reference == proposal:
        return dict(result, status="equal_tree")
    automaton = spot.translate(f"({lf}) xor ({rf})", "TGBA")
    result["automaton"] = automaton.to_str("hoa")
    word = automaton.accepting_word()
    if word is None:
        return dict(result, status="empty_difference")
    witness = assigned_states(automaton, word, sorted(atoms), names)
    loop = len(word.prefix)
    if not 0 <= loop < len(witness):
        raise ValueError("Spot witness has no finite nonempty cycle")
    ref_bit, draft_bit = (evaluate(grounded, witness, loop) for grounded in (reference, proposal))
    if ref_bit == draft_bit:
        raise ValueError("Independent replay did not distinguish the two formulas")
    return dict(result, status="distinct", witness=witness, loop_entry=loop,
                reference_bit=ref_bit, proposal_bit=draft_bit)


def controls(parse):
    bindings = {"prop_1": "p"}
    control = lambda formula: ground(parse(tuple(formula.split())), bindings)
    recurrent = compare(control("globally finally prop_1"), control("finally globally prop_1"), bindings.values())
    if recurrent["status"] != "distinct" or len(recurrent["witness"]) - recurrent["loop_entry"] <= 1:
        raise ValueError("repeating-cycle control did not distinguish the formulas")
    equivalence = compare(control("finally prop_1"), control("not globally not prop_1"), bindings.values())
    if equivalence["status"] != "empty_difference":
        raise ValueError("equivalent control did not produce an empty difference")
    return {"recurrent": recurrent, "equivalent": equivalence}


def run(args):
    if spot.version() != "2.16.3":
        raise ValueError("unexpected Spot version")
    parse = reference_parser(args.parser)
    canaries = controls(parse)
    source = {row["id"]: row for line in verify(args.warehouse, WAREHOUSE).splitlines() if (row := json.loads(line))}
    plans = {entry["id"]: entry for entry in json.loads(args.plans.read_bytes())}
    before = json.loads(args.trace_summary.read_bytes())
    cases = []
    for line in args.gate.read_text(encoding="ascii").splitlines():
        ident, status, formula, binding = line.split("\t")
        if status != "admitted":
            continue
        assignment = dict(item.split("=") for item in binding.split(";"))
        row = source[plans[ident]["row"]]
        authored = {role: label["action_canon"] + ("(" + ",".join(label["args_canon"]) + ")" if label["args_canon"] else "")
                    for role, label in row["prop_dict"].items()}
        reference = ground(parse(tuple(row["grounded_tl"])), authored)
        proposal = ground(parse(tuple(formula.split())), assignment)
        comparison = compare(reference, proposal, set(authored.values()) | set(assignment.values()))
        bounded = before[ident]["first_difference"] is None
        if not bounded and comparison["status"] != "distinct":
            raise ValueError("exact result contradicts a previously observed disagreement")
        cases.append(dict(comparison, id=ident, arm=plans[ident]["arm"], row=plans[ident]["row"],
                          stratum=plans[ident]["stratum"], bounded_match=bounded,
                          binding_match=set(authored.values()) == set(assignment.values())))
    if set(before) != {case["id"] for case in cases}:
        raise ValueError("exact result omitted one or more admitted drafts")
    with args.output.open("x", encoding="ascii") as output:
        json.dump({"spot_version": spot.version(), "controls": canaries, "cases": cases},
                  output, indent=2, sort_keys=True)
        output.write("\n")


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    for field in ("parser", "warehouse", "plans", "gate", "trace_summary", "output"):
        parser.add_argument(field, type=Path)
    run(parser.parse_args())
