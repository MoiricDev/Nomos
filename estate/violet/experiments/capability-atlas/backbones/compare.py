#!/usr/bin/env python3
"""Read pinned native inventories and compare only source-audited numerical coordinates."""

import argparse
from collections import Counter, defaultdict
from contextlib import contextmanager
from hashlib import file_digest, sha256
from itertools import combinations
import json
from math import fsum, prod, sqrt
from pathlib import Path
import re
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1] / "intelligence-modules" / "observations"))
from weights import native_tensors
import numpy as np
import torch

CHUNK = 1 << 18
RELEASES = {
    "weights": "b81c590c618a40bc78c64b66a1b590e62b565b4d2ee433d8c098c2d53eda50eb",
    "weights-supplement": "807514709f33db47976f15ed2aa3aa9623e73dfb9b18abaf0bfd2a5ac8520838",
}
VERIFICATION = "198da02f663093fad8dfbd350d95a99ffe1834748b99bdc2196efadd43a0d3af"
NCM = ("ncm-sudoku-easy", "ncm-tinystories", "ncm-xsum")
AUDITED = {
    "gpt2": "",
    "coconut-prontoqa": "base_causallm.transformer.",
    "codi-gpt2": "codi.base_model.model.transformer.",
}
QWEN = ("qwen-coder-instruct", "opendcoder")
MAPPINGS = (*combinations(AUDITED, 2), QWEN)
DECLARED_DUPLICATES = {
    "coconut-prontoqa": {
        "base_causallm.lm_head.weight": "base_causallm.transformer.wte.weight",
        "embedding.weight": "base_causallm.transformer.wte.weight",
    },
    "codi-gpt2": {
        "codi.base_model.model.lm_head.weight": "codi.base_model.model.transformer.wte.weight",
    },
    "opendcoder": {"lm_head.weight": "model.embed_tokens.weight"},
}
PARAMETER = re.compile(r"(?:^|\.)(?:weights?|bias|A_log|D|log_inv_T|l0_queries|embedding_weight)$")
AUXILIARY = re.compile(
    r"(^inference\.|\.(?:attn_mask_for_masking|lvl_1L|wp_prefix|wp_1L|ema_w_\d+|"
    r"ema_cluster_size_\d+|codebook_hit_\d+|running_mean|running_var|"
    r"num_batches_tracked|H_init|L_init|rotary_emb\.inv_freq)$)"
)
GPT_MASK = re.compile(r"(?:^|\.)h\.\d+\.attn\.(?:bias|masked_bias)$")
GPT_BODY = re.compile(r"h\.\d+\.(?:ln_[12]|attn\.(?:c_attn|c_proj)|mlp\.(?:c_fc|c_proj))\.(?:weight|bias)$")
QWEN_BODY = re.compile(
    r"model\.layers\.\d+\.(?:(?:input_layernorm|post_attention_layernorm)\.weight|"
    r"mlp\.(?:down_proj|gate_proj|up_proj)\.weight|"
    r"self_attn\.(?:[qkv]_proj\.(?:weight|bias)|o_proj\.weight))$"
)
AUX_NAMES = ("constant_or_empty", "known_auxiliary", "other", "parameter_candidate")
METRICS = ("left_square", "right_square", "dot", "difference_square")
NATIVE_ROLES = ("missing_locator", "incompatible", "different_bytes", "same_bytes")


def read_pinned(path, digest):
    data = path.read_bytes()
    if sha256(data).hexdigest() != digest:
        raise ValueError(f"Digest mismatch: {path}")
    return json.loads(data)


def file_hash(path):
    with path.open("rb") as stream:
        return file_digest(stream, "sha256").hexdigest()


def locator(tensor):
    return tuple((type(part).__name__, part) for part in tensor["locator"])


def signature(tensor):
    return tuple(tensor["shape"]), tensor["dtype"]


def identity(tensor):
    return *signature(tensor), tensor["sha256"]


def role(tensor):
    name = tensor["name"]
    if AUXILIARY.search(name) or GPT_MASK.search(name):
        return "known_auxiliary"
    if tensor["element_count"] == 0 or (
        tensor["nonfinite_count"] == 0 and tensor["minimum"] == tensor["maximum"]
    ):
        return "constant_or_empty"
    if (tensor["nonfinite_count"] == 0 and tensor["dtype"].startswith(("float", "bfloat"))
            and PARAMETER.search(name) and not name.startswith("ema.shadow.")):
        return "parameter_candidate"
    return "other"


def aliases(checkpoint, native):
    rows = []
    possible = [(t["name"], t.get("exact_view_group"), "exact_storage_view")
                for t in native.values() if t.get("exact_view_group") not in (None, t["name"])]
    possible.extend((key, representative, "declared_runtime_tie")
                    for key, representative in DECLARED_DUPLICATES.get(checkpoint, {}).items())
    for key, representative, basis in sorted(possible):
        duplicate = identity(native[key]) == identity(native[representative])
        if basis == "exact_storage_view" and not duplicate:
            raise ValueError("An exact storage view has inconsistent digest or metadata")
        rows.append({"name": key, "representative": representative, "basis": basis,
                     "same_content": duplicate, "same_storage_view": (
                         native[key].get("exact_view_group") is not None
                         and native[key]["exact_view_group"] == native[representative].get("exact_view_group")
                     )})
    return rows


def indexed(data):
    named = {t["name"]: t for t in data["tensors"]}
    keyed = {locator(t): t for t in data["tensors"]}
    if len(named) != len(keyed) or len(named) != data["summary"]["tensor_count"]:
        raise ValueError(f"Ambiguous locator: {data['id']}")
    if any(prod(t["shape"]) != t["element_count"] for t in named.values()):
        raise ValueError(f"Incorrect shape accounting: {data['id']}")
    alias_rows = aliases(data["id"], named)
    removed = {row["name"] for row in alias_rows if row["same_content"]}
    return {"manifest": data, "named": named, "keyed": keyed, "alias_rows": alias_rows, "removed": removed}


def read_inventory(survey):
    inventory = {}
    verified = read_pinned(survey / "weights-verification.json", VERIFICATION)
    if verified["index_sha256"] != RELEASES["weights"]:
        raise ValueError("Verification identity mismatch")
    for index, digest in RELEASES.items():
        path = survey / index
        for reference in read_pinned(path / "index.json", digest)["checkpoints"]:
            if reference["id"] == "cram/maze-unique/weight-edit-01":
                continue
            link = reference["manifest"]
            data = read_pinned(path / link["path"], link["sha256"])
            if data["id"] in inventory or data["id"] != reference["id"]:
                raise ValueError(f"Duplicate or inconsistent checkpoint: {data['id']}")
            inventory[data["id"]] = indexed(data)
            inventory[data["id"]]["digest"] = link["sha256"]
    if len(inventory) != 22 or sum(len(x["named"]) for x in inventory.values()) != 2686:
        raise ValueError("Unexpected inventory population")
    return dict(sorted(inventory.items()))


def tally(rows):
    rows = tuple(rows)
    return [len(rows), sum(row["element_count"] for row in rows)]


def strict_join(left, right):
    areas = {name: [[], []] for name in NATIVE_ROLES}
    roles = {name: [[], []] for name in AUX_NAMES}
    for path in sorted(left.keys() | right.keys()):
        a, b = left.get(path), right.get(path)
        if a is None or b is None:
            bucket = "missing_locator"
        elif signature(a) != signature(b):
            bucket = "incompatible"
        elif a["sha256"] != b["sha256"]:
            bucket = "different_bytes"
        else:
            bucket = "same_bytes"
        for side, row in enumerate((a, b)):
            if row is not None:
                areas[bucket][side].append(row)
        if bucket in ("different_bytes", "same_bytes"):
            classes = {role(a), role(b)}
            category = next(name for name in AUX_NAMES if name in classes)
            roles[category][0].append(a)
            if bucket == "same_bytes":
                roles[category][1].append(a)
    return {
        "accounting": {name: [tally(a), tally(b)] for name, (a, b) in areas.items()},
        "compatible_by_class": {
            name: {"total": tally(a), "same_bytes": tally(b)} for name, (a, b) in roles.items()
        },
    }


def strict_pairs(inventory):
    for left, right in combinations(inventory, 2):
        a, b = inventory[left], inventory[right]
        yield {"left": left, "right": right, **strict_join(a["keyed"], b["keyed"]),
               "without_duplicate_aliases": strict_join(
                   {k: t for k, t in a["keyed"].items() if t["name"] not in a["removed"]},
                   {k: t for k, t in b["keyed"].items() if t["name"] not in b["removed"]},
               )}


def content_classes(inventory):
    groups = defaultdict(list)
    for checkpoint, entry in inventory.items():
        for key, tensor in sorted(entry["named"].items()):
            groups[identity(tensor)].append({
                "checkpoint": checkpoint, "name": key, "class": role(tensor),
                "duplicate_alias": key in entry["removed"],
            })
    for (shape, dtype, digest), members in sorted(groups.items()):
        if len({row["checkpoint"] for row in members}) > 1:
            yield {"shape": shape, "dtype": dtype, "sha256": digest, "elements_per_member": prod(shape),
                   "members": members}


def native_file(root, survey, data):
    item = data["manifest"]
    (record,) = item["native_files"]
    if item["id"] == "mamba-130m":
        path = survey.parent / record["archive_relative_dir"] / record["path"]
    else:
        path = root / "baselines" / item["bundle_id"] / item["revision"] / record["path"]
    return path, record


@contextmanager
def open_native(root, survey, data):
    path, record = native_file(root, survey, data)
    native = native_tensors(path, record["format"])
    try:
        tensors = {".".join(map(str, key)): value for key, value in native}
        if (tensors.keys() != data["named"].keys()
                or any(list(t.shape) != data["named"][name]["shape"] or
                       str(t.dtype).removeprefix("torch.") != data["named"][name]["dtype"]
                       for name, t in tensors.items())):
            raise ValueError(f"Native key, dtype or shape mismatch: {path}")
        yield tensors
    finally:
        native.close()


def canonical(key, checkpoint):
    if checkpoint in AUDITED:
        prefix = AUDITED[checkpoint]
        if not key.startswith(prefix):
            return None
        key = key[len(prefix):].replace(".base_layer.", ".") if checkpoint == "codi-gpt2" else key[len(prefix):]
        if key in ("wte.weight", "wpe.weight", "ln_f.weight", "ln_f.bias") or GPT_BODY.fullmatch(key):
            return key
    elif key in ("model.embed_tokens.weight", "model.norm.weight") or QWEN_BODY.fullmatch(key):
        return key
    return None


def coordinate_map(data):
    checkpoint = data["manifest"]["id"]
    mapping = {}
    for name in data["named"]:
        key = canonical(name, checkpoint)
        if key is not None:
            if key in mapping:
                raise ValueError(f"Duplicate mapped coordinate {checkpoint} {key}")
            mapping[key] = name
    expected = 148 if checkpoint in AUDITED else 290
    if len(mapping) != expected:
        raise ValueError(f"Expected {expected} mapped coordinates for {checkpoint}, got {len(mapping)}")
    return mapping


def component(key):
    if key in ("wte.weight", "model.embed_tokens.weight"):
        return "token_embeddings"
    if key == "wpe.weight":
        return "position_embeddings"
    if ".attn." in key or ".self_attn." in key:
        if key.startswith("h."):
            return "attention_" + key.split(".")[3]
        return "attention"
    if ".mlp." in key:
        if key.startswith("h."):
            return "mlp_" + key.split(".")[3]
        return "mlp"
    return "norm"


def source_evidence(root, inventory):
    impl = root / "implementations"
    codi = impl / "zhenyi4/CODI/2c2314662c63e9f482ebc46614ffe9af17a241e5"
    coconut = (impl / "connordilgren/are-lrms-easily-interpretable/"
               "3c0c004e2cec09bdb26861c4fe5e39d2b0278cfe")
    ncm = impl / "HazyResearch/ncm/c70274273f489abc73832b2b98584a8483b6b203"
    paths = [
        codi / "src/model.py", codi / "train.py", codi / "scripts/train_gpt2_gsm8k-aug.sh",
        coconut / "models/multimode_coconut/multimode_coconut_model.py",
        coconut / "src_coconut_multimode/coconut.py",
        ncm / "README.md", ncm / "models/next_concept.py", ncm / "scripts/eval_shard.py",
    ]
    for checkpoint in (*AUDITED, *QWEN):
        item = inventory[checkpoint]["manifest"]
        directory = root / "baselines" / checkpoint / item["revision"]
        paths.extend(sorted(p for p in directory.iterdir()
                            if p.name in {"config.json", "README.md", "tokenizer.json", "modeling_qwen2.py"}))
    for checkpoint in NCM:
        item = inventory[f"{checkpoint}/generator"]["manifest"]
        directory = root / "baselines" / checkpoint / item["revision"]
        paths.extend(directory.rglob("config.yaml"))
    return {str(path.relative_to(root)): file_hash(path) for path in sorted(paths)}


def token_ids(path):
    document = json.loads(path.read_text())
    tokens = {index: token for token, index in document["model"]["vocab"].items()}
    if len(tokens) != len(document["model"]["vocab"]):
        raise ValueError("Tokenizer vocabulary reuses an ID")
    for token in document["added_tokens"]:
        if token["id"] in tokens and tokens[token["id"]] != token["content"]:
            raise ValueError("Tokenizer has conflicting ID meanings")
        tokens[token["id"]] = token["content"]
    return tokens


def qwen_coordinates(root, inventory):
    baseline, peer = (root / "baselines" / key / inventory[key]["manifest"]["revision"] for key in QWEN)
    a = json.loads((baseline / "config.json").read_text())
    b = json.loads((peer / "config.json").read_text())
    dimensions = ("model_type", "hidden_size", "intermediate_size", "hidden_act", "num_attention_heads",
                  "num_hidden_layers", "num_key_value_heads", "rms_norm_eps", "rope_theta", "vocab_size",
                  "tie_word_embeddings")
    if any(a[key] != b[key] for key in dimensions):
        raise ValueError("Qwen2 peer dimensions or module settings changed")
    left, right = (token_ids(folder / "tokenizer.json") for folder in (baseline, peer))
    matched = {i for i in left.keys() & right.keys() if left[i] == right[i]}
    if matched != set(range(len(matched))):
        raise ValueError("Shared Qwen2 token IDs are no longer a contiguous prefix")
    return {"matched_rows": len(matched), "left_declared_rows": len(left), "right_declared_rows": len(right),
            "left_only_ids": sorted(left.keys() - right.keys()), "right_only_ids": sorted(right.keys() - left.keys()),
            "vocab_size_each": a["vocab_size"], "common_module_settings": {d: a[d] for d in dimensions}}


def decimal_metrics(metrics):
    a, b, dot, diff = (metrics[name] for name in METRICS)
    return {"relative_frobenius": sqrt(diff / a) if a else None,
            "cosine": dot / (sqrt(a) * sqrt(b)) if a and b else None}


def fold_metrics(rows):
    fields = ("elements", "exact_value_elements", "same_native_byte_elements", "bf16_round_equal_elements")
    out = {field: sum(row[field] for row in rows if row[field] is not None)
           if any(row[field] is not None for row in rows) else None for field in fields}
    out["tensors"] = len(rows)
    out["same_native_byte_tensors"] = sum(row["same_native_byte_elements"] == row["elements"] for row in rows)
    out["bf16_round_equal_tensors"] = sum(row["bf16_round_equal_elements"] == row["elements"] for row in rows)
    for label in ("released", "reference_bf16", "with_adapter"):
        values = [row[label] for row in rows if row[label] is not None]
        if values:
            sums = {key: fsum(row[key] for row in values) for key in METRICS}
            out[label] = {"tensors": len(values), **decimal_metrics(sums)}
    return out


def native_bits(values):
    return values.view(torch.int16 if values.dtype == torch.bfloat16 else torch.int32).numpy()


def double(values):
    return (values.float() if values.dtype == torch.bfloat16 else values).numpy().astype(np.float64)


def compare_values(left, right, adapter=None, independent=False):
    if left.shape != right.shape or any(t.dtype not in (torch.float32, torch.bfloat16) for t in (left, right)):
        raise ValueError("Incompatible native comparison")
    left, right = left.reshape(-1), right.reshape(-1)
    if adapter is not None:
        adapter = adapter.reshape(-1)
    stats = {key: [] for key in ("released", "reference_bf16", "with_adapter")}
    rounded = left.dtype == torch.float32 and right.dtype == torch.bfloat16
    same_type = left.dtype == right.dtype
    counts = Counter()
    for offset in range(0, left.numel(), CHUNK):
        block = slice(offset, offset + CHUNK)
        a, b = left[block], right[block]
        a64, b64 = (a.double(), b.double()) if independent else (double(a), double(b))
        if not (np.isfinite(a64).all() and np.isfinite(b64).all()):
            raise ValueError("Nonfinite matched coordinate")
        counts["exact_value_elements"] += int((a64 == b64).sum())
        stats["released"].append(moment(a64, b64))
        if same_type:
            counts["same_native_byte_elements"] += int((native_bits(a) == native_bits(b)).sum())
        if rounded:
            ar = a.to(torch.bfloat16)
            counts["bf16_round_equal_elements"] += int((native_bits(ar) == native_bits(b)).sum())
            stats["reference_bf16"].append(moment(ar.double() if independent else double(ar), b64))
        if adapter is not None:
            update = torch.from_numpy(adapter[block]) if independent else adapter[block]
            stats["with_adapter"].append(moment(a64, b64 + update))
    summed = {label: {key: fsum(row[i] for row in moments) for i, key in enumerate(METRICS)} if moments else None
              for label, moments in stats.items()}
    return {**summed, "elements": left.numel(), "exact_value_elements": counts["exact_value_elements"],
            "same_native_byte_elements": counts["same_native_byte_elements"] if same_type else None,
            "bf16_round_equal_elements": counts["bf16_round_equal_elements"] if rounded else None}


def moment(left, right):
    difference = right - left
    if isinstance(left, torch.Tensor):
        return tuple(torch.dot(x, y).item()
                     for x, y in ((left, left), (right, right), (left, right), (difference, difference)))
    return tuple(float(np.dot(x, y))
                 for x, y in ((left, left), (right, right), (left, right), (difference, difference)))


def lora_delta(name, tensors, independent):
    if ".base_layer.weight" not in name or not name.startswith(AUDITED["codi-gpt2"]):
        return None, None
    prefix = name.removesuffix("base_layer.weight")
    an, bn = (prefix + f"lora_{factor}.default.weight" for factor in "AB")
    a, b, base = tensors[an], tensors[bn], tensors[name]
    if a.shape[0] != 128 or b.shape[1] != 128 or tuple(base.shape) != (a.shape[1], b.shape[0]):
        raise ValueError(f"Unexpected LoRA factors or Conv1D weight layout: {name}")
    af, bf = a.numpy().astype(np.float64), b.numpy().astype(np.float64)
    # Conv1D stores the transposed orientation relative to a Linear weight.
    delta = 0.25 * (bf @ af).T.copy()
    square = float(np.square(delta).sum())
    if independent:
        gram_square = 0.25**2 * float(((af @ af.T) * (bf.T @ bf)).sum())
        if not abs(square - gram_square) <= 2e-12 * max(square, gram_square):
            raise ValueError(f"LoRA norm disagrees with Gram identity: {name}")
        alternate = 0.25 * (a.double().T @ b.double().T)
        if not np.allclose(delta, alternate.numpy(), rtol=2e-12, atol=2e-14):
            raise ValueError(f"LoRA update orientation or values disagree: {name}")
    return delta, {"a_name": an, "b_name": bn, "a_elements": a.numel(), "b_elements": b.numel(),
                   "scale": 0.25, "square": square}


def unused_category(data, name):
    checkpoint = data["manifest"]["id"]
    if name in data["removed"]:
        return "duplicate_alias"
    if name in DECLARED_DUPLICATES.get(checkpoint, {}):
        return "separately_stored_head_or_embedding"
    if ".lora_" in name:
        return "lora_factor"
    if name.startswith("prj."):
        return "latent_projection"
    return role(data["named"][name])


def account_unused(data, matched):
    out = defaultdict(lambda: [0, 0])
    for name, tensor in data["named"].items():
        if name in matched:
            if matched[name] < tensor["element_count"]:
                out["excluded_token_tail"][0] += 1
                out["excluded_token_tail"][1] += tensor["element_count"] - matched[name]
        else:
            group = out[unused_category(data, name)]
            group[0] += 1
            group[1] += tensor["element_count"]
    if sum(x[1] for x in out.values()) + sum(matched.values()) != data["manifest"]["summary"]["element_count"]:
        raise ValueError("Numeric overlap and exclusions fail to reconcile")
    return dict(out)


def numeric_pair(root, survey, a, b, tokens, independent):
    left, right = a["manifest"]["id"], b["manifest"]["id"]
    amap, bmap = coordinate_map(a), coordinate_map(b)
    if amap.keys() != bmap.keys():
        raise ValueError(f"Audited coordinates diverged: {left}, {right}")
    rows = []
    with open_native(root, survey, a) as left_tensors, open_native(root, survey, b) as right_tensors:
        for key, an in sorted(amap.items()):
            bn = bmap[key]
            da, db = left_tensors[an], right_tensors[bn]
            take = 50257 if key == "wte.weight" else (tokens["matched_rows"] if key == "model.embed_tokens.weight" else None)
            if take is not None:
                if min(da.shape[0], db.shape[0]) < take:
                    raise ValueError(f"Token overlap exceeds stored rows: {key}")
                da, db = da[:take], db[:take]
            adapter, meta = lora_delta(bn, right_tensors, independent)
            numbers = compare_values(da, db, adapter, independent)
            if meta:
                base_square = numbers["released"]["right_square"]
                meta["relative_frobenius_to_codi_base"] = sqrt(meta["square"] / base_square) if base_square else None
            rows.append({"left": left, "right": right, "coordinate": key, "component": component(key),
                         "left_name": an, "right_name": bn, "left_dtype": a["named"][an]["dtype"],
                         "right_dtype": b["named"][bn]["dtype"],
                         "compared_shape": list(da.shape), "left_role": role(a["named"][an]),
                         "right_role": role(b["named"][bn]), "adapter": meta, **numbers})
    adapter_rows = [row for row in rows if row["adapter"] is not None]
    if right == "codi-gpt2" and len(adapter_rows) != 48:
        raise ValueError("A released LoRA pair is missing from the numeric map")
    grouped = defaultdict(list)
    for row in rows:
        grouped[row["component"]].append(row)
    summary = {"left": left, "right": right,
               "left_unaligned": account_unused(a, {r["left_name"]: r["elements"] for r in rows}),
               "right_unaligned": account_unused(b, {r["right_name"]: r["elements"] for r in rows}),
               "all": fold_metrics(rows),
               "nonconstant_candidates": fold_metrics([row for row in rows if
                   row["left_role"] == row["right_role"] == "parameter_candidate"]),
               "components": {name: fold_metrics(value) for name, value in sorted(grouped.items())}}
    if adapter_rows:
        delta_groups = defaultdict(list)
        for row in adapter_rows:
            delta_groups[row["component"]].append(row)
        summary["adapter"] = {name: {
            "targets": len(group), "a_elements": sum(r["adapter"]["a_elements"] for r in group),
            "b_elements": sum(r["adapter"]["b_elements"] for r in group),
            "relative_frobenius_to_codi_base": sqrt(fsum(r["adapter"]["square"] for r in group)
                                                    / fsum(r["released"]["right_square"] for r in group)),
            "base_only_and_effective_on_targets": fold_metrics(group),
        } for name, group in {"all_projection_targets": adapter_rows, **delta_groups}.items()}
    return summary, rows


def ncm_scope(inventory, pairs):
    result = []
    for task in NCM:
        generator, tokenizer = f"{task}/generator", f"{task}/tokenizer"
        stored = inventory[generator]["named"]
        if any(re.search(r"(?:vqvae|^model\.lm_head.*\.E$|\.E_sq$|\.d_scale$)", name)
               for name in stored):
            raise ValueError(f"Unexpected persisted generator codebook path: {generator}")
        strict = next(row for row in pairs if (row["left"], row["right"]) == (generator, tokenizer))
        result.append({"generator": generator, "tokenizer": tokenizer,
                       "generator_weights": tally(stored.values()),
                       "tokenizer_weights": tally(inventory[tokenizer]["named"].values()),
                       "same_literal_coordinate_bytes": strict["accounting"]["same_bytes"][0],
                       "stored_generator_vqvae_or_frozen_codebook_keys": 0,
                       "tied_codebook_head_runtime": task != "ncm-sudoku-easy"})
    return result


def write_json(path, value):
    path.write_text(json.dumps(value, sort_keys=True, indent=2, allow_nan=False) + "\n")


def write_rows(path, rows):
    with path.open("w") as stream:
        for row in rows:
            stream.write(json.dumps(row, sort_keys=True, separators=(",", ":"), allow_nan=False) + "\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", required=True, type=Path)
    parser.add_argument("--survey", required=True, type=Path, help="Module survey observation directory")
    parser.add_argument("--out", required=True, type=Path)
    parser.add_argument("--revision", required=True)
    parser.add_argument("--independent", action="store_true", help="Replay numerical arithmetic with Torch reductions")
    args = parser.parse_args()
    torch.set_num_threads(1)
    inventory = read_inventory(args.survey)
    args.out.mkdir(mode=0o700, parents=True, exist_ok=False)
    native_hashes = {}
    for checkpoint, entry in inventory.items():
        path, record = native_file(args.root, args.survey, entry)
        digest = file_hash(path)
        if digest != record["sha256"] or path.stat().st_size != record["bytes"]:
            raise ValueError(f"Native weight identity mismatch: {checkpoint}")
        native_hashes[checkpoint] = digest
    pairs = list(strict_pairs(inventory))
    classes = list(content_classes(inventory))
    checkpoints = [
        {"id": name, "native_file_sha256": native_hashes[name], "manifest_sha256": item["digest"],
         "aliases": item["alias_rows"],
         "stored_entries_elements": tally(item["named"].values()),
         "without_duplicate_aliases_entries_elements": tally(
             t for key, t in item["named"].items() if key not in item["removed"]),
         "by_class": {category: tally(t for t in item["named"].values() if role(t) == category)
                      for category in AUX_NAMES}}
        for name, item in inventory.items()
    ]
    sources = source_evidence(args.root, inventory)
    tokens = qwen_coordinates(args.root, inventory)
    summaries, numerics = [], []
    for left, right in MAPPINGS:
        summary, rows = numeric_pair(args.root, args.survey, inventory[left], inventory[right], tokens, args.independent)
        summaries.append(summary)
        numerics.extend(rows)
        print(left, right, len(rows), summary["all"]["released"], flush=True)
    if len({(r["left"], r["right"], r["coordinate"]) for r in numerics}) != len(numerics):
        raise ValueError("Numeric coordinate reused")
    write_rows(args.out / "literal-pairs.jsonl", pairs)
    write_rows(args.out / "content-classes.jsonl", classes)
    write_rows(args.out / "numeric-coordinates.jsonl", numerics)
    write_json(args.out / "result.json", {
        "schema": 1, "code_revision": args.revision, "protocol_sha256": file_hash(HERE / "protocol.md"),
        "exact_index_sha256": RELEASES, "inventory_verification_sha256": VERIFICATION,
        "source_sha256": sources, "numeric_engine": "torch" if args.independent else "numpy",
        "native_file_count": len(checkpoints), "stored_tensor_count": sum(len(e["named"]) for e in inventory.values()),
        "strict_pair_count": len(pairs), "content_class_count": len(classes),
        "numeric_coordinate_count": len(numerics), "checkpoints": checkpoints,
        "numeric_pairs": summaries, "qwen_token_coordinates": tokens,
        "ncm_runtime_dependency": ncm_scope(inventory, pairs),
        "artifacts": {path.name: file_hash(path) for path in sorted(args.out.iterdir())},
    })


if __name__ == "__main__":
    main()
