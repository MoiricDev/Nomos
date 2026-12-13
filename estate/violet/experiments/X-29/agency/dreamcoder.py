"""Replay released DreamCoder solver and compressor on eight public list tasks."""

import importlib.machinery
import importlib.util
import json
import subprocess
import sys
from pathlib import Path


def load_reference(source):
    # The release initializer registers legacy pickle aliases and eagerly imports
    # unrelated neural training modules. JSON solver requests need neither.
    spec = importlib.machinery.ModuleSpec("dreamcoder", loader=None, is_package=True)
    spec.submodule_search_locations = [str(source / "dreamcoder")]
    sys.modules["dreamcoder"] = importlib.util.module_from_spec(spec)

    from dreamcoder.domains.list.listPrimitives import bootstrapTarget_extra
    from dreamcoder.grammar import Grammar
    from dreamcoder.program import Program
    from dreamcoder.type import arrow, tint, tlist

    integer_list = tlist(tint)
    return (
        Grammar.uniform(bootstrapTarget_extra()).json(),
        arrow(integer_list, integer_list).json(),
        Program.parse,
    )


def invoke(path, request):
    result = subprocess.run(
        [path],
        input=json.dumps(request),
        text=True,
        stdout=subprocess.PIPE,
        check=True,
        timeout=40,
    )
    return json.loads(result.stdout)


def exact(parse, program, examples):
    candidate = parse(program).evaluate([])
    try:
        return all(candidate(example["i"]) == example["o"] for example in examples)
    except (IndexError, TypeError, ValueError, ArithmeticError):
        return False


def main(source):
    tasks = json.loads((source / "data/list_tasks.json").read_text())[:8]
    assert len(tasks) == 8
    assert all(len(task["examples"]) == 15 for task in tasks)
    grammar, request_type, parse = load_reference(source)
    request = {
        "DSL": grammar,
        "tasks": [
            {
                "request": request_type,
                "name": task["name"],
                "examples": [
                    {"inputs": [example["i"]], "output": example["o"]}
                    for example in task["examples"][:10]
                ],
                "maximumFrontier": 8,
            }
            for task in tasks
        ],
        "programTimeout": 0.02,
        "nc": 1,
        "timeout": 20.0,
        "lowerBound": 0.0,
        "upperBound": 24.0,
        "budgetIncrement": 1.0,
        "verbose": False,
        "shatter": 10,
    }
    response = invoke(source / "solver", request)
    solved, frontiers = [], []
    for task in tasks:
        name, examples = task["name"], task["examples"]
        solutions = response[name]
        # The release's OCaml solution rows contain logPrior, logLikelihood and program.
        solutions = sorted(solutions, key=lambda row: (-row["logPrior"], row["program"]))
        if not solutions:
            print(json.dumps({"task": name, "frontier_size": 0}), flush=True)
            continue
        winner = solutions[0]["program"]
        print(
            json.dumps(
                {
                    "task": name,
                    "frontier_size": len(solutions),
                    "program": winner,
                    "training_exact": exact(parse, winner, examples[:10]),
                    "suffix_exact": exact(parse, winner, examples[10:]),
                }
            ),
            flush=True,
        )
        solved.append(task)
        frontiers.append({"task": name, "request": request_type, "programs": solutions})

    if not frontiers:
        return
    compression = invoke(
        source / "compression",
        {
            "DSL": grammar,
            "arity": 3,
            "topK": 2,
            "topI": 1,
            "bs": 100,
            "aic": 1.0,
            "pseudoCounts": 30.0,
            "structurePenalty": 1.0,
            "CPUs": 1,
            "iterations": 1,
            "frontiers": frontiers,
        },
    )
    rewritten = compression["frontiers"]
    assert len(rewritten) == len(solved)
    existing = {production["expression"] for production in grammar["productions"]}
    additions = [
        production["expression"]
        for production in compression["DSL"]["productions"]
        if production["expression"] not in existing
    ]
    print(json.dumps({"new_productions": additions}), flush=True)
    for task, frontier in zip(solved, rewritten):
        program = frontier["programs"][0]["program"]
        print(
            json.dumps(
                {
                    "rewritten_task": task["name"],
                    "program": program,
                    "suffix_exact": exact(parse, program, task["examples"][10:]),
                }
            ),
            flush=True,
        )


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
