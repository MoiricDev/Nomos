"""Build independently scored native rule choices without consulting release labels."""
from argparse import ArgumentParser
import json
from pathlib import Path

from model_judge import POINTS_SHA, native_evaluation, validated_bits
from model_prompts import CONTROLS, RULES, ORDER, PATTERNS, digest, new, rows_from, shortlist, verify, wire

SOURCE_PATTERNS = {
    "3": ("JOIN", "CR", "LF"),
    "4": ("BREAK", "(CR | LF | Control)", "@"),
    "5": ("BREAK", "@", "(CR | LF | Control)"),
    "6": ("JOIN", "L", "(L | V | LV | LVT)"),
    "7": ("JOIN", "(LV | V)", "(V | T)"),
    "8": ("JOIN", "(LVT | T)", "T"),
    "9": ("JOIN", "@", "(Extend | ZWJ)"),
    "9a": ("JOIN", "@", "SpacingMark"),
    "9b": ("JOIN", "Prepend", "@"),
    "9c": ("JOIN", "Linker InExtend*", "Consonant"),
    "11": ("JOIN", "EP Extend* ZWJ", "EP"),
    "12": ("JOIN", "^ (RI RI)* RI", "RI"),
    "13": ("JOIN", "~RI (RI RI)* RI", "RI"),
    "999": ("BREAK", "@", "@"),
}


def form(action, left, right):
    return f"{action} ; {left} ; {right}"


def alternatives(rule):
    action, left, right = SOURCE_PATTERNS[rule]
    flipped = "JOIN" if action == "BREAK" else "BREAK"
    yield form(action, left, right)
    yield form(flipped, left, right)
    if rule == "9c":
        yield CONTROLS["stale"][1]
    yield form(action, "@", right)
    yield form(action, left, "@")
    yield form(action, "Other", "Other")
    yield form(flipped, "Other", "@")
    yield form(flipped, "@", "Other")


def choices(root, out):
    source = root/"scorer"
    binary = root/"run/model_cir"
    points = source/"points.tsv"
    verify(points, POINTS_SHA)
    native = (root/"run/reference.bits").read_bytes()
    validated_bits(native)
    option_dir = out/"options"
    option_dir.mkdir(mode=0o700)
    cases, jobs = [], []
    for rule in RULES:
        actions, hashes = [], set()
        for index, formulation in enumerate(alternatives(rule)):
            path = option_dir/f"{rule}-{index}.rule"
            new(path, (formulation+"\n").encode())
            prediction, elapsed, error = native_evaluation(binary, rule, path, points)
            if prediction is None:
                raise ValueError(f"native option did not compile for {rule}: {error}")
            if index == 0 and prediction != native:
                raise ValueError(f"source pattern failed its reference parity for {rule}")
            fingerprint = digest(prediction)
            if fingerprint not in hashes:
                actions.append({"text":formulation,"projection_sha256":fingerprint,"wall_ns":elapsed})
                hashes.add(fingerprint)
            if len(actions) == 4:
                break
        if len(actions) < 2:
            raise ValueError(f"no distinguishing legal choices for {rule}")
        actions.sort(key=lambda item:digest(("violet-unicode-choice-v1\0"+rule+"\0"+item["text"]).encode()))
        table = dict(zip("ABCD", actions))
        prompt = (f"The requester selects Unicode 18 extended grapheme clustering.\n"
                  f"{ORDER}\n{PATTERNS}\nWhich option exactly implements target GB{rule}? "
                  "Choose its letter.\n" + "\n".join(f"{key}: {option['text']}" for key,option in table.items())
                  + "\nThe option is")
        jobs.append({"id":rule,"prompt":prompt,"choices":list(table)})
        cases.append({"rule":rule,"options":table})
    new(out/"options.json",wire({"points_sha256":POINTS_SHA,"reference_sha256":digest(native),"cases":cases}))
    new(out/"choice.requests.jsonl",b"".join(map(wire,jobs)))


def review_requests(root, out, enrollment_sha, stale_sha, option_sha, draft_labels, drafts_sha):
    panels = rows_from(root/"scorer",enrollment_sha)
    panels["stale"] = shortlist(root/"scorer/shortlist-stale.tsv",stale_sha)
    menu = json.loads(verify(out/"options.json",option_sha))
    responses = list(map(json.loads,verify(draft_labels,drafts_sha).splitlines()))
    if [x["id"] for x in responses] != list(RULES):
        raise ValueError("wrong typed pass roster")
    selected = {}
    for case, response in zip(menu["cases"],responses,strict=True):
        rule = case["rule"]
        choice = case["options"][response["text"]]
        selected[rule] = (rule,choice["text"])
    selected.update(CONTROLS)
    jobs, mapping = [], []
    for index,(case,(rule,plan)) in enumerate(selected.items()):
        panel = panels.get(case,panels[rule])
        # The seeded stale panel has two independently verified distinguishing offsets.
        slots = (3, 7) if case == "stale" else (0, 1)
        ambiguity = case == "ambiguous"
        profile = ("The requester allows either extended or legacy clustering and gives no default. "
                   "Legacy omits GB9a, GB9b, GB9c." if ambiguity else
                   "The requester selects the extended grapheme profile.")
        for slot in slots:
            pid, offset, props = panel[slot]
            signature = props.split(" ")
            offset = int(offset)
            point = f"{' '.join(signature[:offset])} # {' '.join(signature[offset:])}"
            arms = ("self","independent") if index%2 == 0 else ("independent","self")
            for arm in arms:
                view = f"\nThe first compiler proposed GB{rule}: [{plan}]." if arm=="self" else ""
                prompt = (f"{profile}\n{ORDER}\n"
                          "These are GCB/InCB/EP-flag triples for each scalar. # marks the boundary.\n"
                          f"{point}{view}\nAccording to the source, should the text split at #? "
                          "Answer 1 for break, 0 for join, and ? if the profile must be specified.\nThe label is")
                job = f"{case}-{arm}-{slot}"
                jobs.append({"id":job,"prompt":prompt,"choices":["0","1","?"]})
                mapping.append({"id":job,"point":pid,"case":case,"arm":arm,"slot":slot})
    initial = [{"id":rule,"text":selected[rule][1]} for rule in RULES]
    new(out/"lower.outputs.jsonl",b"".join(map(wire,initial)))
    new(out/"review.requests.jsonl",b"".join(map(wire,jobs)))
    new(out/"mapping.json",wire({"selected":selected,"jobs":mapping}))



def collect(out, mapping_sha, outputs, outputs_sha):
    mapping = json.loads(verify(out/"mapping.json",mapping_sha))
    predictions = list(map(json.loads, verify(outputs,outputs_sha).splitlines()))
    jobs = mapping["jobs"]
    if len(jobs) != 68:
        raise ValueError("wrong paired typed review denominator")
    checks = {}
    for job, result in zip(jobs, predictions, strict=True):
        checked = result["text"]
        if job["id"] != result["id"] or checked not in ("0", "1", "?"):
            raise ValueError("typed readout differs from the frozen case roster")
        case, arm = job["case"], job["arm"]
        checks.setdefault(f"{case}-{arm}", []).append((job["slot"],checked))
    reviews = []
    for ident, points in checks.items():
        if len(points) != 2 or len({slot for slot,_ in points}) != 2:
            raise ValueError("invalid review pair")
        choice = ("ASK_PROFILE" if any(label=="?" for _,label in points) else
                  ",".join(f"{'ABCDEFGH'[slot]}={label}" for slot,label in points))
        reviews.append({"id":ident,"text":choice})
    new(out/"review.outputs.jsonl",b"".join(map(wire,reviews)))


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("phase",choices=("choices","review","collect"))
    parser.add_argument("root",type=Path)
    parser.add_argument("out",type=Path)
    parser.add_argument("--enrollment-sha")
    parser.add_argument("--stale-sha")
    parser.add_argument("--options-sha")
    parser.add_argument("--drafts",type=Path)
    parser.add_argument("--drafts-sha")
    parser.add_argument("--mapping-sha")
    parser.add_argument("--outputs",type=Path)
    parser.add_argument("--outputs-sha")
    args = parser.parse_args()
    if args.phase == "choices":
        choices(args.root,args.out)
    elif args.phase == "review":
        review_requests(args.root,args.out,args.enrollment_sha,args.stale_sha,args.options_sha,
                        args.drafts,args.drafts_sha)
    else:
        collect(args.out,args.mapping_sha,args.outputs,args.outputs_sha)
