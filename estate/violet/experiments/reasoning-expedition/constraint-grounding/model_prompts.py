"""Freeze paired prompts before opening the official boundary labels."""
from argparse import ArgumentParser
from hashlib import sha256
import json
from pathlib import Path
import re

RULES = ("3", "4", "5", "6", "7", "8", "9", "9a", "9b", "9c", "11", "12", "13", "999")
NATIVE = {group: group for group in RULES}
CONTROLS = {
    "equivalent": ("3", "JOIN ; (CR | CR) ; LF"),
    "stale": ("9c", "JOIN ; Consonant (InExtend | Linker)* Linker (InExtend | Linker)* ; Consonant"),
    "ambiguous": ("9a", "JOIN ; @ ; SpacingMark"),
}
ORDER = """Rules use first match at an interior offset. Interpret these rules according to Unicode 18.
GB3 Join CR followed by LF.
GB4 Break after CR, LF or Control.
GB5 Break before CR, LF or Control.
GB6 Join after L before any of L, V, LV, LVT.
GB7 Join after LV or V before V or T.
GB8 Join after LVT or T before T.
GB9 Join before Extend or ZWJ.
GB9a Join before SpacingMark in the extended profile.
GB9b Join after Prepend in the extended profile.
GB9c In the extended profile join before Consonant when the left ends in a Linker and then zero or more InExtend characters. A preceding Consonant is unnecessary.
GB11 Join before EP if the left ends with EP, then zero or more Extend, then ZWJ.
GB12 Join before RI after an odd-length run of RI reaching the start of text.
GB13 Join before RI after an odd-length run of RI with a non-RI before the run.
GB999 Break everywhere still unhandled."""
PATTERNS = """The rule language is ACTION ; LEFT ; RIGHT. ACTION is JOIN or BREAK.
LEFT matches a suffix on the left; RIGHT matches a prefix on the right.
Use these atoms: CR LF Control L V T LV LVT Extend ZWJ SpacingMark Prepend RI Other
Linker InExtend Consonant EP. A dot matches one character. @ matches empty text.
^ and $ anchor to the original beginning and end. ~ negates one property atom.
Spaces concatenate. Use parentheses for grouping, | for choice, * for zero or more,
and + for one or more. Each pattern must appear; use @ for unconstrained context.
Syntax example: BREAK ; (EP | Other) ; LVT"""
ROW_ID = re.compile(r"[0-9a-f]{24}")
PROBE = re.compile(r"([A-H])=([01])")


def digest(data):
    return sha256(data).hexdigest()


def wire(data):
    return (json.dumps(data, sort_keys=True, separators=(",", ":"))+"\n").encode()


def new(path, data):
    with path.open("xb") as stream:
        stream.write(data)


def verify(path, pin):
    data = path.read_bytes()
    if digest(data) != pin:
        raise ValueError(f"pin mismatch for {path.name}")
    return data


def shortlist(path, pin):
    rows = [line.split("\t") for line in verify(path, pin).decode().splitlines()]
    if (len(rows) != 8 or any(len(r) != 3 or not ROW_ID.fullmatch(r[0]) for r in rows)
            or len({r[0] for r in rows}) != len(rows)):
        raise ValueError("unexpected unlabeled shortlist")
    return rows


def context(rule, panel, ambiguous):
    profile = ("The requester allows extended or legacy clustering and gave no authority "
               "to pick a default. Legacy omits GB9a, GB9b and GB9c." if ambiguous else
               "The requester selects the extended grapheme profile.")
    examples = []
    for label, (_, offset, signature) in zip("ABCDEFGH", panel, strict=True):
        props = signature.split(" ")
        boundary = int(offset)
        if not 0 < boundary < len(props):
            raise ValueError("invalid interior offset")
        examples.append(f"{label}: {' '.join(props[:boundary])} # {' '.join(props[boundary:])}")
    return f"{profile}\n{ORDER}\nReview target GB{rule}.\n" + (
        "The eight unlabeled sequences show GCB/InCB/EP-flag per character. # marks the offset. "
        "None is no InCB property and EP-flag 1 means EP.\n" + "\n".join(examples)
    )


def rows_from(directory, enrollment_pin):
    registration = json.loads(verify(directory/"enrollment.json", enrollment_pin))
    return {rule: shortlist(directory/f"shortlist-{rule}.tsv", registration["shortlist_counts_and_sha256"][rule]["sha256"])
            for rule in RULES}


def lower(rows):
    return [{"id": group, "prompt": context(group, rows[group], False)
             + f"\nTranslate only GB{group}, before the ordered rules around it run. Return exactly one rule line.\n{PATTERNS}"}
            for group in RULES]


def reviewing(rows, drafts):
    expected = {r["id"] for r in drafts}
    if expected != set(RULES) or len(drafts) != len(RULES):
        raise ValueError("incomplete frozen lowering")
    proposals = {r["id"]:r["text"] for r in drafts}
    proposals.update({case: plan for case, (_, plan) in CONTROLS.items()})
    notes = "Choose up to four boundaries useful to check. Apply the profile and ordered rules to them. Return expected final bits, where 1=break and 0=join. Use A=0,B=1 syntax with comma separation and no explanation. If the profile is undecided, return ASK_PROFILE."
    jobs = []
    for index, (case, rule) in enumerate((NATIVE | {name:value[0] for name,value in CONTROLS.items()}).items()):
        source = context(rule, rows.get(case, rows[rule]), case == "ambiguous")
        clean = proposals[case]
        draft = clean if "\n" not in clean and len(clean.encode()) <= 1024 else "MALFORMED"
        arms = ("self", "independent") if index % 2 == 0 else ("independent", "self")
        for arm in arms:
            view = (f"\nThe previous compiler's proposed GB{rule} rule is enclosed in brackets.\n"
                    f"[{draft}]" if arm == "self" else "\nDerive your labels from the source.")
            jobs.append({"id": f"{case}-{arm}", "prompt": source+"\n"+PATTERNS+view+"\n"+notes})
    return jobs


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("phase", choices=("lower", "review"))
    parser.add_argument("enrollment", type=Path)
    parser.add_argument("enrollment_sha")
    parser.add_argument("output", type=Path)
    parser.add_argument("--drafts", type=Path)
    parser.add_argument("--drafts-sha")
    parser.add_argument("--stale-sha")
    args = parser.parse_args()
    panels = rows_from(args.enrollment, args.enrollment_sha)
    if args.stale_sha:
        panels["stale"] = shortlist(args.enrollment/"shortlist-stale.tsv", args.stale_sha)
    if args.phase == "lower":
        prompts = lower(panels)
    else:
        prompts = reviewing(panels, list(map(json.loads, verify(args.drafts, args.drafts_sha).splitlines())))
    payload = b"".join(map(wire, prompts))
    new(args.output, payload)
    print(digest(payload))


if __name__ == "__main__":
    main()
