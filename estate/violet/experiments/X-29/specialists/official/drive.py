"""Bind official NCM artifacts and isolate native CPU inference and grading."""

from argparse import ArgumentParser
from hashlib import file_digest, sha1, sha256
import json
from pathlib import Path
import pickle
import subprocess

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
REGISTRY = Path("/data/violet/public-models")
RUNTIME = Path("/data/violet/composite-v1/proposals/upstream")
NCM_REVISION = "c70274273f489abc73832b2b98584a8483b6b203"
RELEASE_REVISION = "d342ce8aaea58830eef3b8ad473664673e41f692"
DATA_REVISION = "6580ba41a4b0a976dde876fbe84d25327617b0e6"
SOURCE = REGISTRY / "implementations/HazyResearch/ncm" / NCM_REVISION
DIRECT = ROOT / "experiments/intelligence-modules/ncm/upstream.py"
ASSETS = {
    "wmt14-generator.pt": "ae580cbbb400a27b30c616634745d4c9cfa8b66806f936c6c26041e5b9640d4f",
    "wmt14-tokenizer.pt": "74f04176a3cd985e4142761bd7464ea6edb44dc0025c40302b5e45ea0d865702",
    "wmt14-sources.pickle": "62254653c32ce9e8b93576797597381babaab301b10ee0a2a3babec89576ea43",
    "wmt14-references.pickle": "3dcef81d8aeded13f79917cd6b794d2ca9f33223bf35c1fff1c5643eae0df52b",
    "lm1b-generator.pt": "b0789d5a2aad9114d40976d26bd1af09d8cea0b0bec7d385b6a44739f77256fe",
    "lm1b-medium-generator.pt": "5aa4621472c2e658ab343e50d98abc808e4c2c6dd26eaf8535897b6a540c1604",
    "lm1b-large-generator.pt": "ec34d6c56a81f428303b2fa3a8e1615ceee81b7dec7f59380427f46808ec224c",
    "lm1b-tokenizer.pt": "d88aa17b66d730f2cb1fb31c5dbe63888a10da47ed8bea29dcb1f89423c3059c",
    "gpt2-large/model.safetensors": "5f47f3e12f91cd33b662ce7e433b6150ad5512b5884a2cee961b50e9c3bbebce",
}
BLOBS = {"wmt14-config.yaml": "6826002535d2b9b62298f4e041b929232055b6fa",
         "lm1b-config.yaml": "7b8f55d9d966f8a38ab03272fe7ec2b60221bb5b",
         "lm1b-medium-config.yaml": "702222c93354c77984a10ae163efe6d3626bfccc",
         "lm1b-large-config.yaml": "4667606bb5b51920d25e6dc8cf77879450be676c"}
LM_SIZES = {"lm1b": "small", "lm1b-medium": "medium", "lm1b-large": "large"}
TOKENIZERS = {"wmt14": ("qwen-tokenizer", "c1899de289a04d12100db370d81485cdf75e47ca"),
              "lm1b": ("bert-tokenizer", "86b5e0934494bd15c9632b12f734a8a67f723594")}
GPT2_LARGE_REVISION = "32b71b12589c2f8d625668d2335a01cac3249519"
SUPPORT = {
    "qwen-tokenizer": {
        "config.json": "f5c3703b78ae2a478ae15b247e9f855e0ce2107b",
        "merges.txt": "31349551d90c7606f325fe0f11bbb8bd5fa0d7c7",
        "tokenizer.json": "aeb13307a71acd8fe81861d94ad54ab689df773318809eed3cbe794b4492dae4",
        "tokenizer_config.json": "417d038a63fa3de29cfde265caedae14d1a58d92",
        "vocab.json": "4783fe10ac3adce15ac8f358ef5462739852c569",
    },
    "bert-tokenizer": {
        "config.json": "45a2321a7ecfdaaf60a6c1fd7f5463994cc8907d",
        "tokenizer.json": "949a6f013d67eb8a5b4b5b46026217b888021b88",
        "tokenizer_config.json": "e5c73d8a50df1f56fb5b0b8002d7cf4010afdccb",
        "vocab.txt": "fb140275c155a9c7c5a3b3e0e77a9e839594a938",
    },
    "gpt2-large": {
        "config.json": "31587029033088429a7e344901883fa792f75bcc",
        "merges.txt": "226b0752cac7789c48f0cb3ec53eda48b7be36cc",
        "tokenizer.json": "4b988bccc9dc5adacd403c00b4704976196548f8",
        "tokenizer_config.json": "be4d21d94f3b4687e5a54d84bf6ab46ed0f8defd",
        "vocab.json": "1f1d9aaca301414e7f6c9396df506798ff4eb9a6",
    },
}
SHARD = "e1eb550123ec76601d1af9c59c2bb7a81d5ca683a662948fcb4d8164dd510c4a"
MERGE = "6452cb5cc06a2355ab7cd16b9809b7144a557418e9041e4617f3c50aef5655fc"


def digest(path):
    with path.open("rb") as stream:
        return file_digest(stream, "sha256").hexdigest()


def checked(path, expected):
    value = digest(path)
    if value != expected:
        raise ValueError(f"unexpected SHA-256 for {path.name}")
    return value


def blob(data):
    return sha1(f"blob {len(data)}\0".encode() + data).hexdigest()


def support(root, bundle, destination, mounts):
    result = {}
    for name, expected in SUPPORT[bundle].items():
        path = root / bundle / name
        content = path.read_bytes()
        digest = sha256(content).hexdigest()
        if (blob(content) if len(expected) == 40 else digest) != expected:
            raise ValueError(f"{bundle}/{name} differs from its pinned release")
        mounts.append((path, f"{destination}/{name}"))
        result[name] = digest
    return result


def write(path, value):
    with path.open("x", encoding="utf-8") as output:
        json.dump(value, output, indent=2, ensure_ascii=False, allow_nan=False)
        output.write("\n")
    path.chmod(0o400)


class PublishedTextPickle(pickle.Unpickler):
    def find_class(self, module, name):
        raise ValueError(f"unexpected type in public text archive: {module}.{name}")


def texts(path):
    checked(path, ASSETS[path.name])
    with path.open("rb") as source:
        values = PublishedTextPickle(source).load()
    if type(values) is not list or len(values) != 3003 or any(type(value) is not str for value in values):
        raise ValueError("unexpected WMT14 official data")
    return values


def stage(asset, output):
    sources = texts(asset / "wmt14-sources.pickle")
    references = texts(asset / "wmt14-references.pickle")
    indices = range(8, 16)
    if len({sources[index] for index in indices}) != len(indices):
        raise ValueError("WMT14 pilot contains a duplicate source")
    output.mkdir(mode=0o700)
    write(output / "wmt14-cases.json", [{"id": f"wmt14-test-{i}", "source": sources[i]} for i in indices])
    write(output / "wmt14-references.json", [{"id": f"wmt14-test-{i}", "reference": references[i]} for i in indices])
    write(output / "lm1b-cases.json", [42, 0, 1, 2, 3])
    write(output / "fixtures.json", {"dataset_revision": DATA_REVISION,
                                     "wmt14": {"indexes": list(indices), "source": ASSETS["wmt14-sources.pickle"],
                                               "references": ASSETS["wmt14-references.pickle"]},
                                     "lm1b": {"seeds": [42, 0, 1, 2, 3], "samples_per_seed": 1},
                                     "sha256": {name.name: digest(name) for name in sorted(output.glob("*.json"))}})


def launch(operation, task, arm, asset, fixtures, output, predictions, deadline):
    if subprocess.check_output(["git", "-C", str(SOURCE), "rev-parse", "HEAD"], text=True).strip() != NCM_REVISION:
        raise ValueError("native source identity changed")
    components = ("models", "tokenization", "utils", "scripts/eval_shard.py", "scripts/eval_merge.py")
    subprocess.run(["git", "-C", SOURCE, "diff", "--exit-code", "HEAD", "--", *components], check=True)
    config = asset / f"{task}-config.yaml"
    config_bytes = config.read_bytes()
    if blob(config_bytes) != BLOBS[config.name]:
        raise ValueError("release config changed")
    family = "lm1b" if task in LM_SIZES else "wmt14"
    tokenizer, tokenizer_revision = TOKENIZERS[family]
    output.mkdir(mode=0o700)
    mounts = [
        (Path("/usr/lib64"), "/lib64"),
        (RUNTIME / "python/cpython-3.12-linux-x86_64-gnu", "/runtime/python"),
        (RUNTIME / "venv/lib/python3.12/site-packages", "/runtime/packages"),
        (REGISTRY / "runtime/ncm-extras", "/runtime/extras"),
        (HERE / "inside.py", "/app/inside.py"), (DIRECT, "/app/upstream.py"),
        (config, "/input/config.yaml"),
    ]
    mounts += [(SOURCE / name, "/upstream/" + name) for name in components]
    token_files = support(asset, tokenizer, "/tokenizer", mounts)
    scorer_files = {}
    frozen = json.loads((fixtures / "fixtures.json").read_bytes())
    case = fixtures / f"{family}-cases.json"
    input_hashes = {case.name: checked(case, frozen["sha256"][case.name])}
    model_hashes = {}
    source_hashes = {"native_shard": checked(SOURCE / "scripts/eval_shard.py", SHARD),
                     "native_merge": checked(SOURCE / "scripts/eval_merge.py", MERGE),
                     "adapter": digest(HERE / "inside.py"), "cpu_shard": digest(DIRECT)}
    if operation == "infer":
        mounts.append((case, "/input/cases.json"))
        for role in ("generator", "tokenizer"):
            filename = f"{task if role == 'generator' else family}-{role}.pt"
            path = asset / filename
            model_hashes[filename] = checked(path, ASSETS[filename])
            place = f"/weights/{family}"
            if family == "lm1b" and role == "generator":
                place += f"/{LM_SIZES[task]}"
            mounts.append((path, f"{place}/{role}.pt"))
    else:
        output_hashes = json.loads((predictions / "outputs.json").read_bytes())
        raw = predictions / "predictions.json"
        input_hashes[raw.name] = checked(raw, output_hashes[raw.name])
        mounts.append((raw, "/input/predictions.json"))
        if task == "wmt14":
            references = fixtures / "wmt14-references.json"
            input_hashes[references.name] = checked(references, frozen["sha256"][references.name])
            mounts += [(references, "/input/references.json"), (asset / "score-packages", "/score-packages")]
        else:
            weight = "gpt2-large/model.safetensors"
            model_hashes[weight] = checked(asset / weight, ASSETS[weight])
            mounts.append((asset / weight, "/scorer-model/model.safetensors"))
            scorer_files = support(asset, "gpt2-large", "/scorer-model", mounts)
    write(output / "identity.json", {
        "operation": operation, "task": task, "arm": arm, "weights_revision": RELEASE_REVISION,
        "inputs_sha256": input_hashes, "model_sha256": model_hashes, "source_sha256": source_hashes,
        "tokenizer_revision": tokenizer_revision, "tokenizer_sha256": token_files,
        "scorer_revision": GPT2_LARGE_REVISION if scorer_files else None, "scorer_support_sha256": scorer_files,
        "config_sha256": digest(config), "protocol_sha256": digest(HERE / "protocol.md"),
        "runtime": "CPU four intra-op threads and one inter-op thread",
    })
    command = [
        "/usr/bin/bwrap", "--unshare-all", "--unshare-user", "--disable-userns",
        "--die-with-parent", "--new-session", "--clearenv", "--cap-drop", "ALL",
        "--dev", "/dev", "--proc", "/proc", "--size", "67108864", "--tmpfs", "/tmp",
        "--setenv", "HOME", "/tmp", "--setenv", "LANG", "C.UTF-8",
        "--setenv", "PYTHONPATH", "/app:/runtime/extras:/runtime/packages:/score-packages",
        "--setenv", "TOKENIZERS_PARALLELISM", "false", "--setenv", "CUDA_VISIBLE_DEVICES", "",
    ]
    for local, remote in mounts:
        command.extend(("--ro-bind", str(local.resolve(strict=True)), remote))
    command += ["--bind", str(output.resolve()), "/out", "--remount-ro", "/", "--chdir", "/tmp",
                "--", "/runtime/python/bin/python3.12", "-B", "-s", "/app/inside.py", operation, task]
    if operation == "infer":
        command.append(arm)
    subprocess.run(command, env={}, stdin=subprocess.DEVNULL, timeout=deadline, check=True)
    results = {name.name: digest(name) for name in sorted(output.iterdir()) if name.is_file()}
    for name in results:
        (output / name).chmod(0o400)
    write(output / "outputs.json", results)


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("operation", choices=("stage", "infer", "score"))
    parser.add_argument("asset", type=Path)
    parser.add_argument("fixtures", type=Path)
    parser.add_argument("--task", choices=("wmt14", *LM_SIZES))
    parser.add_argument("--arm", choices=("release", "guided", "no-penalties"))
    parser.add_argument("--output", type=Path)
    parser.add_argument("--predictions", type=Path)
    parser.add_argument("--deadline", type=int, default=205)
    args = parser.parse_args()
    if args.operation == "stage":
        stage(args.asset, args.fixtures)
    else:
        if args.task is None or args.arm is None or args.output is None or (args.operation == "score" and args.predictions is None):
            parser.error("provide task, arm, output and frozen predictions where appropriate")
        if args.arm not in {"release", "guided" if args.task == "wmt14" else "no-penalties"}:
            parser.error("arm does not belong to this task")
        launch(args.operation, args.task, args.arm, args.asset, args.fixtures, args.output, args.predictions, args.deadline)


if __name__ == "__main__":
    main()
