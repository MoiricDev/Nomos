"""Run a native SONAR or Marian stage from stdin using offline allowlisted assets."""

import base64
import hashlib
import json
import sys
import time

import numpy as np
import torch


def main():
    stage = sys.argv[1]
    packet = json.load(sys.stdin)
    started = time.monotonic()
    torch.set_num_threads(4)
    torch.set_num_interop_threads(1)
    torch.manual_seed(28112026)
    if stage == "marian":
        from transformers import MarianMTModel, MarianTokenizer

        model = MarianMTModel.from_pretrained("/marian", local_files_only=True).eval()
        tokenizer = MarianTokenizer.from_pretrained("/marian", local_files_only=True)
        ready = time.monotonic()
        translated = []
        for i in range(0, len(packet), 2):
            tokens = tokenizer(packet[i : i + 2], padding=True, return_tensors="pt")
            output = model.generate(
                **tokens, num_beams=5, max_new_tokens=96, do_sample=False
            )
            translated.extend(tokenizer.batch_decode(output, skip_special_tokens=True))
        result = {"french": translated}
    elif stage == "encode":
        from sonar.inference_pipelines.text import TextToEmbeddingModelPipeline

        model = TextToEmbeddingModelPipeline(
            "x29_sonar_encoder", "x29_sonar_encoder", dtype=torch.float32
        )
        ready = time.monotonic()
        vectors = (
            model.predict(packet, source_lang="eng_Latn", batch_size=2)
            .cpu()
            .numpy()
            .astype("<f4")
        )
        if vectors.shape != (8, 1024) or not np.isfinite(vectors).all():
            raise ValueError("unexpected SONAR representation")
        result = {
            "vectors": base64.b64encode(vectors.tobytes()).decode("ascii"),
            "shape": list(vectors.shape),
            "dtype": "<f4",
        }
    elif stage == "decode":
        from sonar.inference_pipelines.text import EmbeddingToTextModelPipeline

        model = EmbeddingToTextModelPipeline(
            "x29_sonar_decoder", "x29_sonar_decoder", dtype=torch.float32
        )
        ready = time.monotonic()
        original = torch.from_numpy(
            np.frombuffer(
                base64.b64decode(packet["vectors"], validate=True), dtype="<f4"
            )
            .reshape(8, 1024)
            .copy()
        )
        moved = torch.roll(original, -1, dims=0)
        restored = torch.roll(moved, 1, dims=0)
        digest = lambda v: hashlib.sha256(v.numpy().tobytes()).hexdigest()
        result = {
            "initial_sha256": digest(original),
            "shuffled_sha256": digest(moved),
            "restored_sha256": digest(restored),
        }
        for label, vectors, language in [
            ("english", original, "eng_Latn"),
            ("french", original, "fra_Latn"),
            ("shuffled_french", moved, "fra_Latn"),
            ("restored_french", restored, "fra_Latn"),
        ]:
            result[label] = model.predict(
                vectors,
                target_lang=language,
                batch_size=2,
                beam_size=5,
                max_gen_len=(0.0, 96),
            )
    else:
        raise ValueError("unknown stage")
    result["load_seconds"] = ready - started
    result["inference_seconds"] = time.monotonic() - ready
    print(json.dumps(result, ensure_ascii=False, allow_nan=False))


if __name__ == "__main__":
    with torch.inference_mode():
        main()
