"""Public X-16 wire format, artifact I/O and token substitution for Rust compilation."""

from hashlib import sha256
import json
import re

RANGE = range(-(2**31), 2**31)
ARITHMETIC = ("+", "-", "*")
FIXED_ARITHMETIC = (*ARITHMETIC, "min", "max")
COMPARISONS = ("<", "<=", "==", "!=", ">=", ">")


def canonical_bytes(value):
    return json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(",", ":")).encode()


def digest(value):
    return sha256(canonical_bytes(value)).hexdigest()


def write_json(path, value):
    with path.open("x", encoding="utf-8") as stream:
        stream.write(canonical_bytes(value).decode() + "\n")
    path.chmod(0o400)


def write_rows(path, rows):
    with path.open("xb") as stream:
        for row in rows:
            stream.write(canonical_bytes(row) + b"\n")
    path.chmod(0o400)


def read_rows(path):
    with path.open("rb") as stream:
        return [json.loads(line) for line in stream]


def assignment_ids(width):
    return [format(value, f"0{width}b") for value in range(1 << width)]


def pool_manifest(request):
    case = request["case"]
    public = bytes.fromhex(digest(case))
    pool = assignment_ids(len(case["choices"]))
    tie_order = sorted(pool, key=lambda bits: (sha256(public + bits.encode("ascii")).digest(), bits))
    return {"id": request["id"], "projection_sha256": public.hex(), "pool": pool, "tie_order": tie_order}

def symbol(op):
    if "fixed" in op:
        return op["fixed"]
    return "{" + str(op["slot"]) + "}"


def template(node):
    match node["node"]:
        case "x" | "y":
            return node["node"]
        case "literal":
            return str(node["value"])
        case "value_slot":
            return symbol(node)
        case "binary":
            left, right = template(node["left"]), template(node["right"])
            op = symbol(node["op"])
            if op in ("min", "max"):
                return f"i32::{op}({left}, {right})"
            return f"({left} {op} {right})"
        case "branch":
            test = node["test"]
            condition = f"{template(test['left'])} {symbol(test['op'])} {template(test['right'])}"
            return f"(if {condition} {{ {template(node['then'])} }} else {{ {template(node['else'])} }})"
    raise ValueError(f"unknown expression node {node['node']!r}")


def render(case, bits):
    # Trusted compile path: substitute only legal tokens for each verified template slot.
    choices = case["choices"]
    if not 3 <= len(choices) <= 6 or len(bits) != len(choices) or set(bits) - {"0", "1"}:
        raise ValueError("invalid assignment")
    if any(len(pair) != 2 for pair in choices):
        raise ValueError("expected exactly two choices at each hole")
    validate_tokens(case["ast"], choices)
    rendered_template = template(case["ast"])
    if rendered_template != case["template"]:
        raise ValueError("public template and typed AST disagree")
    slots = re.findall(r"\{(\d+)\}", rendered_template)
    if sorted(map(int, slots)) != list(range(len(choices))):
        raise ValueError("template needs one occurrence of each declared slot")
    return re.sub(
        r"\{(\d+)\}",
        lambda match: choices[int(match[1])][int(bits[int(match[1])])],
        rendered_template,
    )


def validate_tokens(node, choices):
    def accepted(op, legal):
        if set(op) == {"fixed"}:
            options = [op["fixed"]]
        elif set(op) == {"slot"} and type(op["slot"]) is int and 0 <= op["slot"] < len(choices):
            options = choices[op["slot"]]
            if legal == FIXED_ARITHMETIC:
                legal = ARITHMETIC
        else:
            raise ValueError("invalid operator definition")
        if not all(option in legal for option in options):
            raise ValueError("operator has incompatible tokens")

    match node["node"]:
        case "x" | "y":
            return
        case "literal":
            if type(node["value"]) is not int or node["value"] not in RANGE:
                raise ValueError("invalid i32 literal")
        case "value_slot":
            slot = node["slot"]
            if type(slot) is not int or not 0 <= slot < len(choices):
                raise ValueError("invalid value slot")
            for token in choices[slot]:
                if token not in ("x", "y") and (
                    not re.fullmatch(r"0|-?[1-9][0-9]{0,9}", token) or int(token) not in RANGE
                ):
                    raise ValueError("invalid value slot token")
        case "binary":
            accepted(node["op"], FIXED_ARITHMETIC)
            validate_tokens(node["left"], choices)
            validate_tokens(node["right"], choices)
        case "branch":
            test = node["test"]
            accepted(test["op"], COMPARISONS)
            for expression in (test["left"], test["right"], node["then"], node["else"]):
                validate_tokens(expression, choices)
        case _:
            raise ValueError("unknown expression node")
