"""Select public development cases without consulting rankings or grading material."""
from collections import defaultdict
from hashlib import sha256
import json
from pathlib import Path

PUBLIC_RELEASE = "f92798b818953ae6efd5ac0114fb4b9cb46b72cabb79bbbce238403bea2739cc"


def development(source):
    data = Path(source).read_bytes()
    if sha256(data).hexdigest() != PUBLIC_RELEASE:
        raise ValueError("unexpected X-16 development release")
    strata = defaultdict(list)
    ids = set()
    for line in data.splitlines():
        row = json.loads(line)
        ident = row["id"]
        if (set(row) != {"id", "case"} or ident in ids
                or set(row["case"]) != {"ast", "choices", "public_examples", "template"}):
            raise ValueError("invalid public projection")
        ids.add(ident)
        strata[len(row["case"]["choices"])].append(row)
    if set(strata) != {3, 4, 5, 6} or min(map(len, strata.values())) < 8:
        raise ValueError("incomplete development strata")
    for rows in strata.values():
        rows.sort(key=lambda r: sha256(("violet/composite-v1/" + r["id"]).encode()).digest())
    for block in range(2):
        yield [strata[size][index] for index in range(4 * block, 4 * block + 4)
               for size in sorted(strata)]
