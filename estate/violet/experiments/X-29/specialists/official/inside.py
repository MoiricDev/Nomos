"""Run the released NCM evaluation sources with local CPU assets."""

from contextlib import redirect_stdout
import io
import json
import os
from pathlib import Path
import pickle
import sys

from omegaconf import OmegaConf
import torch


def emit(path, value):
    with Path(path).open("x", encoding="utf-8") as output:
        json.dump(value, output, indent=2, ensure_ascii=False, allow_nan=False)
        output.write("\n")


def infer(task, arm):
    from upstream import cpu_source

    config = OmegaConf.load("/input/config.yaml")
    config.tokenizer.pre_tokenizer.model_id = "/tokenizer"
    size = task.partition("-")[2] or "small"
    ckpt = "/weights/wmt14" if task == "wmt14" else f"/weights/lm1b/{size}"
    data = json.loads(Path("/input/cases.json").read_bytes())
    if task == "wmt14":
        with Path("/out", config.data.test).open("xb") as target:
            pickle.dump([row["source"] for row in data], target)
        parameters = ["--n", str(len(data)), "--bs", str(len(data))]
        if arm == "guided":
            parameters += ["--cfg", "1.0"]
    else:
        if list(config.eval.seeds) != data:
            raise ValueError("published seeds differ from frozen cases")
        parameters = ["--n", "1", "--bs", "1"]
        if arm == "no-penalties":
            parameters += ["--freq", "0", "--mu", "0", "--adj", ""]
    OmegaConf.save(config, "/out/config.yaml")
    shard = "/upstream/scripts/eval_shard.py"
    sys.argv = [shard, "--checkpoint-dir", ckpt, "--data-dir", "/out",
                "--config", "/out/config.yaml", "--out", "/out/native.pickle", *parameters]
    namespace = {"__name__": "__main__"}
    exec(compile(cpu_source(Path(shard)), shard, "exec"), namespace)
    result = namespace["out"]
    if result["idxs"] != list(range(len(data))) or len(result["raw_ids"]) != len(data):
        raise ValueError("native case coverage changed")
    if task == "wmt14":
        token_counts = [len(namespace["src_tok"](row["source"])["input_ids"]) for row in data]
        rows = [{"id": row["id"], "raw_ids": raw, "text": text, "prefix_ids": prefix,
                 "source_token_count": source_length}
                for row, raw, text, prefix, source_length in zip(
                    data, result["raw_ids"], result["hyps"], result["prefix_ids"], token_counts, strict=True)]
    else:
        if result["seeds"] != data:
            raise ValueError("native generation seed order changed")
        rows = [{"seed": seed, "raw_ids": raw, "text": text}
                for seed, raw, text in zip(result["seeds"], result["raw_ids"], result["hyps"], strict=True)]
    expected = 64 if task == "wmt14" else 128
    if not all(len(row["raw_ids"]) == expected for row in rows):
        raise ValueError("native decoder width changed")
    emit("/out/predictions.json", rows)
    emit("/out/model.json", {
        "task": task, "arm": arm, "cases": len(rows), "torch_version": torch.__version__,
        "generator_parameters": sum(p.numel() for p in namespace["net"].parameters()),
        "tokenizer_parameters": sum(p.numel() for p in namespace["tk"].vqvae.parameters()),
        "generator_stored_tensors": len(namespace["sd"]["model"]),
        "generator_stored_elements": sum(p.numel() for p in namespace["sd"]["model"].values()),
        "tokenizer_runtime_state_elements": sum(p.numel() for p in namespace["tk"].vqvae.state_dict().values()),
        "levels": list(namespace["tk"].vqvae.vq.levels),
    })


def metrics(task, stdout):
    lines = [line.split() for line in stdout.splitlines()]
    if task == "wmt14":
        header = next(i for i, line in enumerate(lines) if line[:1] == ["BLEU"])
        values = list(map(float, lines[header + 1]))
        from sacrebleu import __version__
        return dict(zip(("bleu", "bleu_lowercase", "chrf", "word_count_ratio"), values, strict=True),
                    sacrebleu_version=__version__)
    seed_metrics = [{"seed": int(line[0]), "gen_ppl": float(line[1]), "entropy": float(line[2])}
                    for line in lines if len(line) == 3 and line[0].isdigit()]
    summary = next(line for line in lines if line[:1] == ["mean"])
    return {"mean_gen_ppl": float(summary[1]), "mean_entropy": float(summary[2]), "seeds": seed_metrics}


def score(task):
    release = OmegaConf.load("/input/config.yaml")
    release.tokenizer.pre_tokenizer.model_id = "/tokenizer"
    if task != "wmt14":
        release.eval.ref_model = "/scorer-model"
    OmegaConf.save(release, "/out/config.yaml")
    rows = json.loads(Path("/input/predictions.json").read_bytes())
    references = [""] * len(rows)
    if task == "wmt14":
        held = json.loads(Path("/input/references.json").read_bytes())
        if [row["id"] for row in rows] != [row["id"] for row in held]:
            raise ValueError("prediction and reference IDs differ")
        references = [row["reference"] for row in held]
    elif [row["seed"] for row in rows] != list(release.eval.seeds):
        raise ValueError("prediction seed coverage differs")
    with Path("/out/frozen-shard.pickle").open("xb") as target:
        pickle.dump({"idxs": list(range(len(rows))), "hyps": [row["text"] for row in rows],
                     "refs": references, "seeds": [row["seed"] for row in rows if "seed" in row],
                     "raw_ids": [row["raw_ids"] for row in rows]}, target)
    merge = Path("/upstream/scripts/eval_merge.py")
    source = merge.read_text().replace(".cuda()", ".cpu()").replace('"cuda"', '"cpu"') if task != "wmt14" else merge.read_text()
    sys.argv = [str(merge), "--config", "/out/config.yaml", "--glob", "/out/frozen-shard.pickle"]
    captured = io.StringIO()
    with redirect_stdout(captured):
        exec(compile(source, str(merge), "exec"), {"__name__": "__main__"})
    display = captured.getvalue()
    with Path("/out/upstream-stdout.txt").open("x", encoding="utf-8") as output:
        output.write(display)
    emit("/out/metrics.json", {"cases": len(rows), **metrics(task, display)})


def main():
    operation, task, *options = sys.argv[1:]
    torch.set_num_threads(4)
    torch.set_num_interop_threads(1)
    os.environ.update(NCM_ROOT="/upstream", TORCH_FORCE_WEIGHTS_ONLY_LOAD="1",
                      HF_HUB_OFFLINE="1", TRANSFORMERS_OFFLINE="1")
    if operation == "infer":
        infer(task, *options)
    elif operation == "score":
        score(task)
    else:
        raise ValueError("expected infer or score")


if __name__ == "__main__":
    main()
