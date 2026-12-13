"""Call pinned CPU inference runtimes on public questions. Answer keys are unmounted."""

import argparse
import json
import subprocess
import time
import urllib.error
import urllib.request
from importlib import metadata
from pathlib import Path
from types import SimpleNamespace

PROMPT = "Solve this math problem. Return only the final number.\n\n"
LIMIT = 24


def model_and_tokenizer(arm):
    import torch
    from transformers import AutoConfig, AutoModelForCausalLM, AutoTokenizer

    model_path = "/inputs/tokenizer" if arm == "i2s" else "/inputs/model"
    torch.set_num_threads(3)
    torch.set_num_interop_threads(1)
    tokenizer = AutoTokenizer.from_pretrained(model_path, local_files_only=True)
    if arm == "i2s":
        return None, tokenizer
    if arm != "littlebit2":
        model = AutoModelForCausalLM.from_pretrained(model_path, local_files_only=True, dtype=torch.bfloat16)
        return model.eval(), tokenizer

    from quantization.utils.quant_util import _load_and_process_state_dict, apply_littlebit_patch
    from quantization.modules import LittleBitLinear

    config = AutoConfig.from_pretrained(model_path, local_files_only=True)
    options = SimpleNamespace(
        model_id=model_path, **json.loads(Path(model_path, "littlebit_config.json").read_text())
    )
    with torch.device("meta"):
        model = AutoModelForCausalLM.from_config(config)
        apply_littlebit_patch(model, options, do_train=False)
    state, unpacked = _load_and_process_state_dict(model_path, torch.bfloat16)
    if not unpacked:
        raise ValueError("Expected packed LittleBit factors")
    model.load_state_dict(state, strict=True, assign=True)
    del state
    layer_count = 0
    for module in model.modules():
        if isinstance(module, LittleBitLinear):
            module._binarized = True
            layer_count += 1
        if hasattr(module, "inv_freq"):
            module.__init__(config=config, device=torch.device("cpu"))
    if layer_count != 252 or any(t.is_meta for t in (*model.parameters(), *model.buffers())):
        raise ValueError(f"Unexpected materialization, LittleBit projection count {layer_count}")
    return model.eval(), tokenizer


def request(method, endpoint, data=None):
    payload = None if data is None else json.dumps(data).encode()
    req = urllib.request.Request(
        "http://127.0.0.1:17781/" + endpoint, method=method, data=payload,
        headers={"Content-Type": "application/json"},
    )
    with urllib.request.urlopen(req, timeout=60) as response:
        return json.load(response)


def wait_for_server(server):
    deadline = time.monotonic() + 40
    while time.monotonic() < deadline:
        if server.poll() is not None:
            raise RuntimeError(f"BitNet server exited: {server.returncode}")
        try:
            status = request("GET", "health")
            if status.get("status") == "ok":
                return
        except (urllib.error.URLError, TimeoutError):
            time.sleep(0.05)
    raise TimeoutError("BitNet server did not become ready")


def run(arm, cases, out):
    import_started = time.monotonic()
    model, tokenizer = model_and_tokenizer(arm)
    startup = time.monotonic() - import_started
    server = None
    if arm == "i2s":
        server = subprocess.Popen(
            ["/bin-native/llama-server", "-m", "/inputs/model.gguf", "-t", "3", "-tb", "3",
             "-c", "512", "-np", "1", "--host", "127.0.0.1", "--port", "17781"],
            stdout=subprocess.DEVNULL, stderr=(out / "server.log").open("w"),
        )
    try:
        if server:
            wait_for_server(server)
        load_seconds = time.monotonic() - import_started
        (out / "runtime.json").write_text(json.dumps({
            "arm": arm, "model_tokenizer_load_s": startup, "ready_s": load_seconds,
            "python_packages": {name: metadata.version(name)
                                for name in ("torch", "transformers", "safetensors", "accelerate")},
        }, indent=2) + "\n")
        with (out / "outputs.jsonl").open("x") as output:
            for index, case in enumerate(cases):
                text = tokenizer.apply_chat_template(
                    [{"role": "user", "content": PROMPT + case["question"]}],
                    tokenize=False, add_generation_prompt=True, enable_thinking=False,
                )
                start = time.monotonic()
                if server:
                    token_ids = tokenizer(text, add_special_tokens=False)["input_ids"]
                    result = request("POST", "completion", {
                        "prompt": token_ids, "n_predict": LIMIT, "temperature": 0,
                        "cache_prompt": False, "seed": 0, "stop": ["<|eot_id|>"],
                    })
                    decoded = result["content"]
                    timing = result.get("timings", {})
                    count = result.get("tokens_predicted", timing.get("predicted_n"))
                    input_tokens = result.get("tokens_evaluated", timing.get("prompt_n"))
                else:
                    import torch

                    encoded = tokenizer(text, return_tensors="pt", add_special_tokens=False)
                    input_tokens = encoded.input_ids.shape[-1]
                    with torch.inference_mode():
                        generated = model.generate(**encoded, do_sample=False, max_new_tokens=LIMIT)
                    remainder = generated[0, input_tokens:]
                    count = remainder.numel()
                    decoded = tokenizer.decode(remainder, skip_special_tokens=True)
                    timing = {}
                elapsed = time.monotonic() - start
                output.write(json.dumps({
                    "id": case["id"], "text": decoded, "input_tokens": input_tokens,
                    "new_tokens": count, "seconds": elapsed, "first_request": index == 0,
                    "engine_timing": timing,
                }, ensure_ascii=False) + "\n")
                output.flush()
    finally:
        if server:
            server.terminate()
            try:
                server.wait(timeout=3)
            except subprocess.TimeoutExpired:
                server.kill()
                server.wait()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("arm", choices=("i2s", "packed", "bf16-master", "littlebit2"))
    args = parser.parse_args()
    run(args.arm, json.loads(Path("/inputs/cases.json").read_text()), Path("/outputs"))
