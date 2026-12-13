"""Run one released SONAR phase with a public waveform or embedding projection."""

import base64
from hashlib import sha256
import json
import sys
from time import monotonic

import numpy as np
import torch


def encode(payload):
    from sonar.inference_pipelines.speech import SpeechToEmbeddingModelPipeline

    model = SpeechToEmbeddingModelPipeline("x29_sonar_speech_eng", fbank_dtype=torch.float32)
    ready = monotonic()
    arms = {}
    for arm, paths in payload.items():
        values = model.predict(paths, batch_size=2, n_parallel=1, n_prefetched_batches=1)
        values = values.cpu().numpy().astype("<f4")
        if values.shape != (8, 1024) or not np.isfinite(values).all():
            raise ValueError("unexpected speech embeddings")
        encoding = values.tobytes()
        arms[arm] = {
            "vectors": base64.b64encode(encoding).decode("ascii"),
            "sha256": sha256(encoding).hexdigest(),
        }
    return ready, arms


def decode(payload):
    from sonar.inference_pipelines.text import EmbeddingToTextModelPipeline

    model = EmbeddingToTextModelPipeline("x29_sonar_decoder", "x29_sonar_decoder", dtype=torch.float32)
    ready = monotonic()
    arms = {}
    for arm, encoded in payload.items():
        vectors = np.frombuffer(base64.b64decode(encoded, validate=True), dtype="<f4").reshape(8, 1024)
        predictions = model.predict(
            torch.from_numpy(vectors.copy()), target_lang="eng_Latn", batch_size=2,
            beam_size=5, max_gen_len=(0.0, 96),
        )
        if len(predictions) != 8:
            raise ValueError("incomplete speech predictions")
        arms[arm] = predictions
    return ready, arms


def main():
    started = monotonic()
    torch.set_num_threads(4)
    torch.set_num_interop_threads(1)
    torch.manual_seed(28112026)
    phase = {"encode": encode, "decode": decode}[sys.argv[1]]
    ready, arms = phase(json.load(sys.stdin))
    print(json.dumps({
        "arms": arms, "load_seconds": ready - started, "inference_seconds": monotonic() - ready,
    }, ensure_ascii=False, allow_nan=False))


if __name__ == "__main__":
    with torch.inference_mode():
        main()
