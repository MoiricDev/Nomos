"""Grade both members of two frozen image-only controls."""

from argparse import ArgumentParser
from hashlib import sha256
import json
from pathlib import Path

from grade import canonical, indexed


def main():
    parser = ArgumentParser(description=__doc__)
    for name in ("input", "keys", "predictions", "prior", "output"):
        parser.add_argument(name, type=Path)
    args = parser.parse_args()
    artifacts = {name: getattr(args, name).read_bytes() for name in ("input", "keys", "predictions", "prior")}
    inputs = indexed(artifacts["input"])
    keys = indexed(artifacts["keys"])
    predictions = indexed(artifacts["predictions"])
    vocabulary = set(json.loads(artifacts["prior"])["answer_vocabulary"])
    if inputs.keys() != keys.keys() or predictions.keys() != keys.keys() or len(keys) != 4:
        raise ValueError("four frozen case IDs and identical coverage required")
    pairs = []
    for pair in range(2):
        ids = [key for key in keys if keys[key]["pair"] == pair]
        if (len(ids) != 2 or len({inputs[i]["question"] for i in ids}) != 1
                or len({inputs[i]["image_sha256"] for i in ids}) != 2 or len({keys[i]["answer"] for i in ids}) != 2):
            raise ValueError("pair violates same-text/different-image/distinct-target requirements")
        for identifier in ids:
            visible = inputs[identifier]
            prediction = predictions[identifier]
            if (visible["image_sha256"] != prediction["image_sha256"]
                    or sha256(visible["question"].encode()).hexdigest() != prediction["question_sha256"]):
                raise ValueError("model did not receive the corresponding original image and exact question")
        answers = [canonical(predictions[i]["completion"]) for i in ids]
        valid = [answer in vocabulary for answer in answers]
        exact = [legal and answer == keys[i]["answer"] for i, answer, legal in zip(ids, answers, valid, strict=True)]
        pairs.append({"id": pair, "valid": sum(valid), "exact": sum(exact), "passed": all(exact),
                      "distinct_predictions": len(set(answers)) == len(answers),
                      "distinct_pixel_tensors": len({predictions[i]["pixel_tensor_sha256"] for i in ids}) == 2})
    with args.output.open("x") as stream:
        json.dump({"pairs": pairs, "admitted": all(p["passed"] and p["distinct_pixel_tensors"] for p in pairs),
                   "hashes": {name: sha256(raw).hexdigest() for name, raw in artifacts.items()}}, stream, indent=2)
        stream.write("\n")


if __name__ == "__main__":
    main()
