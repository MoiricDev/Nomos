"""Fit a lexical and position-template artifact on the official COGS training split."""
import argparse
from collections import Counter, defaultdict
import json
from pathlib import Path
import re
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "local-benchmarks"))
from campaign_runner import encode
from run import write_new

TERM = re.compile(r"(?P<lemma>\w+) (?:\. (?P<role>[\w .]+) )?\( x _ (?P<index>\d+)(?: , (?P<other>x _ \d+|\w+))? \)")


def parse(line):
    sentence, logical, _ = line.split("\t")
    tokens = sentence.split()
    terms, verbs, nouns, names = [], {}, set(), set()
    units = logical.replace(" AND ", " ; ").split(" ; ")
    roles = defaultdict(list)
    for text in units:
        definite = text.startswith("* ")
        match = TERM.fullmatch(text.removeprefix("* "))
        if not match:
            raise ValueError("training logical form does not match the fixture grammar")
        index = int(match["index"])
        lemma, role, other = match["lemma"], match["role"], match["other"]
        if role and role.split()[0] != "nmod":
            verbs[index] = (tokens[index].lower(), lemma)
            roles[index].append(role)
        if not role:
            nouns.add(tokens[index].lower())
        if other is not None:
            if other.startswith("x _ "):
                other = int(other[4:])
            else:
                names.add(other)
                other = tokens.index(other)
        terms.append(dict(index=index, role=role, other=other, definite=definite))
    signature = " ".join(
        "V" if i in verbs else "NAME" if word in names
        else "N" if i > 0 and tokens[i - 1].lower() in {"a", "an", "the"}
        else word.lower()
        for i, word in enumerate(tokens)
    )
    return signature, terms, verbs, nouns, names, roles


def fit(source):
    stems, intransitive = defaultdict(Counter), defaultdict(Counter)
    nouns, names = set(), set()
    templates = defaultdict(Counter)
    for line in source.read_text().splitlines():
        word, logical, category = line.split("\t")
        if category == "primitive":
            if logical == word and word.istitle():
                names.add(word)
            elif logical == f"LAMBDA a . {word} ( a )":
                nouns.add(word)
            elif logical.startswith("LAMBDA ") and f"{word} . " in logical:
                role = "theme" if f"{word} . theme ( e , a )" in logical and "AND" not in logical else "agent"
                forms = [word, word + "ed"] if not word.endswith("e") else [word, word + "d"]
                if word.endswith("y") and len(word) > 1 and word[-2] not in "aeiou":
                    forms.append(word[:-1] + "ied")
                if len(word) >= 3 and word[-2] in "aeiou" and word[-3] not in "aeiou" and word[-1] in "bdgmnprt":
                    forms.append(word + word[-1] + "ed")
                for form in forms:
                    if not stems[form]:
                        stems[form][word] += 1
                    if not intransitive[(form, word)]:
                        intransitive[(form, word)][role] += 1
            continue
        signature, terms, verbs, ns, ps, roles = parse(line)
        nouns.update(ns)
        names.update(ps)
        for index, (word, lemma) in verbs.items():
            stems[word][lemma] += 1
            if len(roles[index]) == 1:
                intransitive[(word, lemma)][roles[index][0]] += 1
        templates[signature][encode(terms)] += 1
    verbs = {}
    for word, options in sorted(stems.items()):
        lemma = options.most_common(1)[0][0]
        roles = intransitive[(word, lemma)]
        role = roles.most_common(1)[0][0] if roles else "agent"
        verbs[word] = [lemma, role]
    return {"verbs": verbs, "nouns": sorted(nouns), "names": sorted(names),
            "templates": {signature: json.loads(counter.most_common(1)[0][0])
                          for signature, counter in templates.items()}}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("train", type=Path)
    parser.add_argument("model", type=Path)
    args = parser.parse_args()
    write_new(args.model, encode(fit(args.train)))
