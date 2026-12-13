"""Rank unlabeled boundary points from frozen native option projections."""
from argparse import ArgumentParser
import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

from model_judge import POINTS_SHA, native_evaluation, validated_bits
from model_prompts import RULES, digest, new, verify, wire


def run(compiler, selector, menu_path, menu_sha, points, out):
    menu = json.loads(verify(menu_path, menu_sha))
    if menu["points_sha256"] != POINTS_SHA or [case["rule"] for case in menu["cases"]] != list(RULES):
        raise ValueError("menu and finite point domain differ")
    raw_points = verify(points, POINTS_SHA).decode().splitlines()
    descriptors = []
    for line in raw_points:
        ident, offset, context = line.split("\t")
        descriptors.append(f"{ident}\t{len(context.split(' '))}\t{offset}")
    selected = []
    with TemporaryDirectory(prefix=".witness-option-", dir=out.parent) as temporary:
        plan = Path(temporary)/"plan.txt"
        for case in menu["cases"]:
            if len(case["options"]) != 4:
                raise ValueError("four distinct projections required")
            columns = []
            for option in case["options"].values():
                plan.write_text(option["text"]+"\n")
                prediction, _, diagnostic = native_evaluation(compiler,case["rule"],plan,points)
                if prediction is None or digest(prediction) != option["projection_sha256"]:
                    raise ValueError(f"option projection changed: {diagnostic}")
                columns.append(validated_bits(prediction))
            matrix = "".join(f"{desc}\t{''.join(map(str,bits))}\n"
                             for desc, bits in zip(descriptors,zip(*columns,strict=True),strict=True))
            finished = subprocess.run([selector],input=matrix,text=True,capture_output=True,
                                      check=True,timeout=10)
            first,second,count = finished.stdout.strip().split("\t")
            selected.append({"id":case["rule"],"points":[first,second],
                             "separated_pairs":int(count),"total_pairs":6})
    result = {"schema":"violet-unicode-oracle-blind-probe-selection-v1",
              "points_sha256":POINTS_SHA,"options_sha256":menu_sha,"cases":selected}
    data = wire(result)
    new(out,data)
    print(digest(data))


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("compiler",type=Path)
    parser.add_argument("selector",type=Path)
    parser.add_argument("menu",type=Path)
    parser.add_argument("menu_sha")
    parser.add_argument("points",type=Path)
    parser.add_argument("out",type=Path)
    args = parser.parse_args()
    run(args.compiler,args.selector,args.menu,args.menu_sha,args.points,args.out)
