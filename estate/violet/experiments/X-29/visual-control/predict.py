"""Invoke the official SmolVLM model on an original RGB image and question."""

from hashlib import sha256
from io import BytesIO
import json
from pathlib import Path
import resource
import sys
from time import monotonic_ns

from PIL import Image
import torch
from transformers import AutoModelForVision2Seq, AutoProcessor


INPUT = Path("/input")
CHECKPOINT = Path("/checkpoint")
INSTRUCTION = "Give only the short answer, without explanation."


def main():
    torch.set_num_threads(4)
    torch.set_num_interop_threads(1)
    processor = AutoProcessor.from_pretrained(CHECKPOINT, local_files_only=True, trust_remote_code=False)
    model = AutoModelForVision2Seq.from_pretrained(
        CHECKPOINT,
        local_files_only=True,
        trust_remote_code=False,
        torch_dtype=torch.float32,
        attn_implementation="eager",
    ).eval()
    print(
        json.dumps({"startup_peak_rss_kib": resource.getrusage(resource.RUSAGE_SELF).ru_maxrss}),
        file=sys.stderr,
    )
    for line in (INPUT / "cases.jsonl").read_bytes().splitlines():
        row = json.loads(line)
        if set(row) != {"id", "question", "image_sha256"}:
            raise ValueError("candidate view permits only question, PNG identity, and opaque case ID")
        if not row["id"].startswith("case-") or not row["id"][5:].isascii() or not row["id"][5:].isdigit():
            raise ValueError("case ID is not an opaque local index")
        start = monotonic_ns()
        raw_png = (INPUT / f"{row['id']}.png").read_bytes()
        png_hash = sha256(raw_png).hexdigest()
        if png_hash != row["image_sha256"]:
            raise ValueError("received PNG differs from the case manifest")
        with Image.open(BytesIO(raw_png)) as original:
            if original.format != "PNG":
                raise ValueError("unexpected input image format")
            image = original.convert("RGB")
        messages = [
            {
                "role": "user",
                "content": [
                    {"type": "image"},
                    {"type": "text", "text": row["question"] + "\n" + INSTRUCTION},
                ],
            }
        ]
        prompt = processor.apply_chat_template(messages, add_generation_prompt=True)
        if len(prompt.encode()) > 32 * 1024:
            raise ValueError("text request exceeded its UTF-8 budget")
        inputs = processor(text=prompt, images=[image], return_tensors="pt")
        pixels = inputs["pixel_values"]
        input_count = inputs["input_ids"].shape[-1]
        image_tokens = int((inputs["input_ids"] == model.config.image_token_id).sum().item())
        if image_tokens == 0 or pixels.ndim != 5 or pixels.shape[0] != 1 or pixels.shape[1] == 0:
            raise ValueError("native visual path did not receive image tensors and visual tokens")
        with torch.inference_mode():
            output = model.generate(**inputs, max_new_tokens=12, do_sample=False)
        answer_tokens = output[:, input_count:]
        answer = processor.batch_decode(answer_tokens, skip_special_tokens=True)[0]
        result = {
            "id": row["id"],
            "completion": answer,
            "image_sha256": png_hash,
            "question_sha256": sha256(row["question"].encode()).hexdigest(),
            "image_size": image.size,
            "image_bytes": len(raw_png),
            "request_utf8_bytes": len(prompt.encode()),
            "pixel_shape": list(pixels.shape),
            "pixel_tensor_sha256": sha256(pixels.contiguous().numpy().tobytes()).hexdigest(),
            "image_tokens": image_tokens,
            "input_tokens": input_count,
            "generated_tokens": answer_tokens.shape[-1],
            "case_wall_ns": monotonic_ns() - start,
            "peak_rss_kib": resource.getrusage(resource.RUSAGE_SELF).ru_maxrss,
        }
        print(json.dumps(result, sort_keys=True), flush=True)


if __name__ == "__main__":
    main()
