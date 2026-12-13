"""Execute one pinned local audiovisual or text model inside Violet's offline sandbox."""

import base64
from hashlib import sha256
from io import BytesIO
import json
from pathlib import Path
import resource
import sys
from time import monotonic_ns

import numpy as np
import torch


CHECKPOINT = Path("/checkpoint")


def checked_bytes(path, expected):
    data = Path(path).read_bytes()
    if sha256(data).hexdigest() != expected:
        raise ValueError("projected artifact hash mismatch")
    return data


def speech(mode, rows):
    if mode == "speech_encoder":
        from sonar.inference_pipelines.speech import SpeechToEmbeddingModelPipeline
        model = SpeechToEmbeddingModelPipeline("x29_sonar_speech_eng", fbank_dtype=torch.float32)
        for row in rows:
            checked_bytes(row["file"], row["sha256"])
        values = model.predict([r["file"] for r in rows], batch_size=2, n_parallel=1,
                               n_prefetched_batches=1).cpu().numpy().astype("<f4")
        if values.shape != (len(rows), 1024):
            raise ValueError(f"invalid speech embedding shape: {values.shape}")
        for row, vector in zip(rows, values, strict=True):
            result = {"id": row["id"], "input_sha256": row["sha256"]}
            if np.isfinite(vector).all():
                raw = vector.tobytes()
                result.update(vector=base64.b64encode(raw).decode("ascii"), vector_sha256=sha256(raw).hexdigest())
            else:
                result.update(status="unavailable", reason="nonfinite_speech_embedding")
            yield result
    else:
        from sonar.inference_pipelines.text import EmbeddingToTextModelPipeline
        model = EmbeddingToTextModelPipeline("x29_sonar_decoder", "x29_sonar_decoder", dtype=torch.float32)
        tensors = []
        for row in rows:
            data = base64.b64decode(row["vector"], validate=True)
            if len(data) != 4096 or sha256(data).hexdigest() != row["vector_sha256"]:
                raise ValueError("unexpected speech embedding")
            tensors.append(np.frombuffer(data, dtype="<f4"))
        predicted = model.predict(torch.from_numpy(np.stack(tensors)), target_lang="eng_Latn",
                                  batch_size=2, beam_size=5, max_gen_len=(0.0, 96))
        for row, candidate in zip(rows, predicted, strict=True):
            yield {"id": row["id"], "input_sha256": row["vector_sha256"], "text": candidate}


def vision(rows):
    from PIL import Image
    from transformers import AutoModelForVision2Seq, AutoProcessor

    processor = AutoProcessor.from_pretrained(CHECKPOINT, local_files_only=True, trust_remote_code=False)
    model = AutoModelForVision2Seq.from_pretrained(
        CHECKPOINT, local_files_only=True, trust_remote_code=False,
        torch_dtype=torch.float32, attn_implementation="eager").eval()
    for row in rows:
        raw = checked_bytes(row["file"], row["sha256"])
        with Image.open(BytesIO(raw)) as source:
            if source.format != "PNG":
                raise ValueError("unexpected contact sheet format")
            image = source.convert("RGB")
        messages = [{"role": "user", "content": [
            {"type": "image"}, {"type": "text", "text": row["prompt"]}]}]
        prompt = processor.apply_chat_template(messages, add_generation_prompt=True)
        inputs = processor(text=prompt, images=[image], return_tensors="pt")
        if (inputs["input_ids"] == model.config.image_token_id).sum().item() <= 0:
            raise ValueError("native visual path did not receive image tokens")
        width = inputs["input_ids"].shape[-1]
        prediction = model.generate(**inputs, max_new_tokens=40, do_sample=False)[:, width:]
        yield {"id": row["id"], "input_sha256": row["sha256"],
               "prompt_sha256": sha256(row["prompt"].encode()).hexdigest(),
               "text": processor.batch_decode(prediction, skip_special_tokens=True)[0]}


def movie(rows):
    from transformers import AutoVideoProcessor, VJEPA2ForVideoClassification

    processor = AutoVideoProcessor.from_pretrained(CHECKPOINT, local_files_only=True, trust_remote_code=False)
    model, loading = VJEPA2ForVideoClassification.from_pretrained(
        CHECKPOINT, local_files_only=True, trust_remote_code=False, dtype=torch.float32,
        attn_implementation="sdpa", output_loading_info=True,
    )
    if any(loading.values()):
        raise ValueError("published checkpoint did not load exactly")
    model.eval()
    for row in rows:
        raw = checked_bytes(row["file"], row["sha256"])
        frames = np.frombuffer(raw, dtype=np.uint8).reshape(16, 256, 256, 3)
        for condition, visible in (("ordered", frames), ("reversed", frames[::-1])):
            start = monotonic_ns()
            tensors = processor(videos=visible.copy(), do_sample_frames=False, return_tensors="pt")
            samples = tensors["pixel_values_videos"]
            if list(samples.shape) != [1, 16, 3, 256, 256]:
                raise ValueError("inconsistent native frame contract")
            vector = model.vjepa2(**tensors).last_hidden_state.detach()
            if list(vector.shape) != [1, 2048, 1024] or not torch.isfinite(vector).all():
                raise ValueError("unexpected V-JEPA features")
            pooled = vector.mean(1).flatten().numpy().astype("<f4").tobytes()
            yield {"id": row["id"], "input_sha256": row["sha256"], "condition": condition,
                   "pixel_sha256": sha256(samples.contiguous().numpy().tobytes()).hexdigest(),
                   "features_sha256": sha256(vector.contiguous().numpy().tobytes()).hexdigest(),
                   "pooled": base64.b64encode(pooled).decode("ascii"), "elapsed_ns": monotonic_ns()-start}


def text(rows):
    from transformers import AutoModelForCausalLM, AutoTokenizer

    tokenizer = AutoTokenizer.from_pretrained(CHECKPOINT, local_files_only=True, trust_remote_code=False)
    model = AutoModelForCausalLM.from_pretrained(
        CHECKPOINT, local_files_only=True, trust_remote_code=False, torch_dtype=torch.float32,
    ).eval()
    for row in rows:
        messages = [{"role": "user", "content": row["prompt"]}]
        formatted = tokenizer.apply_chat_template(messages, add_generation_prompt=True, tokenize=False)
        ids = tokenizer(formatted, add_special_tokens=False, return_tensors="pt")
        length = ids["input_ids"].shape[-1]
        value = {"id": row["id"], "prompt_sha256": sha256(row["prompt"].encode()).hexdigest(),
                 "prompt_tokens": length, "status": "context_limit"}
        metered = "max_input_tokens" in row
        if metered:
            value["output_tokens"] = 0
        if length <= row.get("max_input_tokens", 1536):
            limit = row.get("max_new_tokens", 96)
            inferred = model.generate(**ids, max_new_tokens=limit, do_sample=False,
                                      temperature=None, top_p=None, top_k=None,
                                      pad_token_id=tokenizer.eos_token_id)
            generated = inferred[0, length:]
            if metered:
                if inferred.shape[-1] < length or generated.shape[-1] > limit:
                    raise ValueError("native generation returned an invalid sequence length")
                value["output_tokens"] = generated.shape[-1]
            value.update(status="delivered", text=tokenizer.decode(generated, skip_special_tokens=True))
        yield value


def main():
    torch.set_num_threads(4)
    torch.set_num_interop_threads(1)
    torch.manual_seed(31112026)
    mode = sys.argv[1]
    rows = json.load(sys.stdin)
    if not isinstance(rows, list) or not 1 <= len(rows) <= 24:
        raise ValueError("expected a bounded nonempty inference batch")
    with torch.inference_mode():
        records = speech(mode, rows) if mode in ("speech_encoder", "speech_decoder") else {
            "vision": vision, "movie": movie, "text": text,
        }[mode](rows)
        for record in records:
            record["peak_rss_kib"] = resource.getrusage(resource.RUSAGE_SELF).ru_maxrss
            print(json.dumps(record, sort_keys=True, ensure_ascii=False, allow_nan=False), flush=True)


if __name__ == "__main__":
    main()
