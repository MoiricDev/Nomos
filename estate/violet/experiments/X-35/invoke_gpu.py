#!/usr/bin/python3
"""Bounded GPU inference runner for Study X-35 (4 groups / 5 checkpoints, free + constrained)."""
from hashlib import file_digest, sha256
import json
import os
from pathlib import Path
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request

ROOT = Path(__file__).resolve().parents[2]
GPU_MANIFEST = Path(__file__).resolve().with_name("gpu.json")
PROMPTS_DIR = Path("/data/violet/x35-runs")
NOMINATION_PATH = PROMPTS_DIR / "confirm_nomination.json"
BDF = "00000000:01:00.0"
DMEM_KEY = f"nvidia/{BDF}/vidmem"

SLOT_TO_MODEL = {
    "dev-qwen05b": ("dev", "qwen2.5-coder-0.5b-instruct"),
    "dev-qwen15b": ("dev", "qwen2.5-coder-1.5b-instruct-q4_k_m"),
    "dev-qwen3-17b": ("dev", "qwen3-1.7b-q4_k_m"),
    "dev-rwkv7-04b": ("dev", "rwkv7-g1d-0.4b-q4_k_m"),
    "dev-rwkv7-15b": ("dev", "rwkv7-g1d-1.5b-q4_k_m"),
}


def sha256_file(path: Path) -> str:
    with path.open("rb") as f:
        return file_digest(f, "sha256").hexdigest()


def pick_free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def current_cgroup_dir() -> Path | None:
    try:
        for line in Path("/proc/self/cgroup").read_text().splitlines():
            if line.startswith("0::/"):
                return Path("/sys/fs/cgroup") / line[4:]
    except OSError:
        return None
    return None


def sample_vram_bytes(cg_dir: Path | None) -> int:
    if cg_dir is not None:
        try:
            for line in (cg_dir / "dmem.current").read_text().splitlines():
                parts = line.split()
                if len(parts) == 2 and parts[0] == DMEM_KEY:
                    return int(parts[1])
        except OSError:
            pass
    return 0


def sample_proc_rss_bytes(pid: int) -> int:
    try:
        for line in Path(f"/proc/{pid}/status").read_text().splitlines():
            if line.startswith("VmHWM:") or line.startswith("VmRSS:"):
                kb = int(line.split()[1])
                if line.startswith("VmHWM:"):
                    return kb * 1024
    except OSError:
        pass
    return 0


def http_json(url: str, payload: dict | None = None, timeout: float = 30.0) -> tuple[int, dict | str]:
    data = None if payload is None else json.dumps(payload).encode("utf-8")
    headers = {"Content-Type": "application/json"} if data is not None else {}
    req = urllib.request.Request(url, data=data, headers=headers, method="POST" if data is not None else "GET")
    try:
        with urllib.request.urlopen(req, timeout=timeout) as resp:
            raw = resp.read().decode("utf-8", errors="replace")
            try:
                return resp.status, json.loads(raw)
            except json.JSONDecodeError:
                return resp.status, raw
    except urllib.error.HTTPError as e:
        raw = e.read().decode("utf-8", errors="replace")
        return e.code, raw
    except Exception as e:
        return 0, str(e)


def wait_server_ready(proc: subprocess.Popen, health_url: str, timeout_s: float = 90.0) -> float:
    t0 = time.monotonic()
    deadline = t0 + timeout_s
    while time.monotonic() < deadline:
        if proc.poll() is not None:
            raise RuntimeError(f"inference server exited early with code {proc.returncode}")
        code, _ = http_json(health_url, None, timeout=2.0)
        if code == 200:
            return (time.monotonic() - t0) * 1000.0
        time.sleep(0.15)
    raise TimeoutError(f"server did not become ready within {timeout_s}s at {health_url}")


def stop_server_cleanly(proc: subprocess.Popen, cg_dir: Path | None) -> None:
    if proc.poll() is None:
        proc.terminate()
        try:
            proc.wait(timeout=5.0)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait(timeout=5.0)
    # Wait briefly for CUDA context teardown so gpu_worker sees 0 retained VRAM.
    for _ in range(40):
        if sample_vram_bytes(cg_dir) == 0:
            break
        time.sleep(0.05)


def run_single_model(
    manifest_path: Path,
    expected_manifest_sha: str,
    expected_engine_sha: str,
    prompts_data: dict,
    out_dir: Path,
    cg_dir: Path | None,
) -> dict:
    if sha256_file(manifest_path) != expected_manifest_sha:
        raise ValueError(f"manifest digest mismatch for {manifest_path}")
    manifest = json.loads(manifest_path.read_text())
    model_id = manifest["id"]
    arch = manifest["architecture"]
    local_dir = Path(manifest["local_dir"]).resolve()
    weight_path = local_dir / manifest["primary_weight"]["file"]
    if sha256_file(weight_path) != manifest["primary_weight"]["sha256"]:
        raise ValueError(f"weight digest mismatch for {weight_path}")
    engine_bin = Path(manifest["runtime"]["engine_binary"])
    if sha256_file(engine_bin) != expected_engine_sha:
        raise ValueError(f"engine binary digest mismatch for {engine_bin}")

    split = prompts_data["split"]
    sys_prompt = prompts_data["system_prompt"]
    cir_schema = prompts_data["cir_json_schema"]
    cases = prompts_data["cases"]

    port = pick_free_port()
    is_llama = manifest["runtime"]["engine"].startswith("llama-")
    peak_vram = 0
    peak_rss = 0
    log_path = out_dir / f"{model_id}.server.log"

    env = os.environ.copy()
    env["HF_HUB_OFFLINE"] = "1"
    env["TRANSFORMERS_OFFLINE"] = "1"
    tmp_toml = None
    tmp_gguf_dir = None

    if is_llama:
        engine_dir = str(engine_bin.parent)
        prev_ld = env.get("LD_LIBRARY_PATH", "")
        env["LD_LIBRARY_PATH"] = f"{engine_dir}:{prev_ld}" if prev_ld else engine_dir
        cmd = [
            str(engine_bin),
            "-m", str(weight_path),
            "--host", "127.0.0.1",
            "--port", str(port),
            "-c", "1024",
            "-np", "1",
            "-ngl", "99",
            "--seed", "42",
            "--no-webui",
        ]
        health_url = f"http://127.0.0.1:{port}/health"
    else:
        is_gguf = weight_path.suffix == ".gguf"
        serve_dir = local_dir
        if is_gguf:
            tmp_gguf_dir = Path(tempfile.mkdtemp(prefix="x35-gguf-"))
            (tmp_gguf_dir / weight_path.name).symlink_to(weight_path)
            serve_dir = tmp_gguf_dir
        toml_lines = [
            'command = "serve"',
            "[server]",
            'host = "127.0.0.1"',
            f"port = {port}",
            "no_ui = true",
            "[runtime]",
            "max_seqs = 1",
            "prefix_cache_n = 0",
            "[paged_attn]",
            'mode = "auto"',
            'kv_cache = "2048tokens"',
            "[[models]]",
            f'model_id = "{serve_dir}"',
        ]
        if is_gguf:
            toml_lines.append("max_model_len = 2048")
            toml_lines.append("[models.format]")
            toml_lines.append(f'quantized_file = "{weight_path.name}"')
        tmp_f = tempfile.NamedTemporaryFile("w", suffix=".toml", delete=False)
        tmp_f.write("\n".join(toml_lines) + "\n")
        tmp_f.close()
        tmp_toml = Path(tmp_f.name)
        cmd = [
            str(engine_bin),
            "--seed", "42",
            "--token-source", "none",
            "from-config",
            "--file", str(tmp_toml),
        ]
        health_url = f"http://127.0.0.1:{port}/v1/models"

    def update_peaks(pid: int) -> None:
        nonlocal peak_vram, peak_rss
        peak_vram = max(peak_vram, sample_vram_bytes(cg_dir))
        peak_rss = max(peak_rss, sample_proc_rss_bytes(pid))

    with log_path.open("wb") as log_f:
        proc = subprocess.Popen(cmd, env=env, stdout=log_f, stderr=subprocess.STDOUT)
        try:
            cold_load_ms = wait_server_ready(proc, health_url, timeout_s=120.0)
            update_peaks(proc.pid)

            # Determine exact model name reported by mistral.rs /v1/models
            served_model = model_id
            if not is_llama:
                code, info = http_json(health_url, None, timeout=5.0)
                if code == 200 and isinstance(info, dict) and info.get("data"):
                    served_model = info["data"][0]["id"]

            # Warmup request (excluded from warm cluster latencies) + probe constrained request format.
            constrained_style = "response_format"
            if is_llama:
                _ = http_json(
                    f"http://127.0.0.1:{port}/completion",
                    {
                        "prompt": "User: Reply with JSON.\n\nAssistant: ",
                        "n_predict": 16,
                        "temperature": 0.0,
                        "seed": 42,
                        "json_schema": cir_schema,
                    },
                    timeout=30.0,
                )
            else:
                warm_req = {
                    "model": served_model,
                    "messages": [
                        {"role": "system", "content": "Output valid JSON."},
                        {"role": "user", "content": "Return status abstain_ambiguous with empty lists."},
                    ],
                    "temperature": 0.0,
                    "max_tokens": 32,
                    "seed": 42,
                    "response_format": {
                        "type": "json_schema",
                        "json_schema": {
                            "name": "cir_proposal",
                            "schema": cir_schema,
                        },
                    },
                }
                if arch == "qwen3":
                    warm_req["enable_thinking"] = False
                code, _ = http_json(f"http://127.0.0.1:{port}/v1/chat/completions", warm_req, timeout=30.0)
                if code != 200:
                    # Fallback probe with grammar field
                    warm_req.pop("response_format", None)
                    warm_req["grammar"] = {"type": "json_schema", "value": cir_schema}
                    code2, _ = http_json(f"http://127.0.0.1:{port}/v1/chat/completions", warm_req, timeout=30.0)
                    if code2 == 200:
                        constrained_style = "grammar"
                    else:
                        raise RuntimeError(f"mistralrs constrained warmup failed: {code} / {code2}")
            update_peaks(proc.pid)

            outputs_meta = {}
            for dec_mode in ("free", "constrained"):
                drafts = []
                for case in cases:
                    t0 = time.monotonic()
                    raw_out = ""
                    ptok = None
                    ctok = None
                    err = None
                    if is_llama:
                        prompt = f"User: {sys_prompt}\n\n{case['user_prompt']}\n\nAssistant: "
                        payload = {
                            "prompt": prompt,
                            "n_predict": 220 if dec_mode == "free" else 180,
                            "temperature": 0.0,
                            "seed": 42,
                            "stop": ["\n\nUser:", "\n\n\n"],
                        }
                        if dec_mode == "constrained":
                            payload["json_schema"] = cir_schema
                        code, resp = http_json(f"http://127.0.0.1:{port}/completion", payload, timeout=25.0)
                        if code == 200 and isinstance(resp, dict):
                            raw_out = resp.get("content", "")
                            ptok = resp.get("tokens_evaluated")
                            ctok = resp.get("tokens_predicted")
                        else:
                            err = f"http_{code}: {str(resp)[:240]}"
                    else:
                        payload = {
                            "model": served_model,
                            "messages": [
                                {"role": "system", "content": sys_prompt},
                                {"role": "user", "content": case["user_prompt"]},
                            ],
                            "temperature": 0.0,
                            "max_tokens": 220 if dec_mode == "free" else 180,
                            "seed": 42,
                        }
                        if arch == "qwen3":
                            payload["enable_thinking"] = False
                        if dec_mode == "constrained":
                            if constrained_style == "response_format":
                                payload["response_format"] = {
                                    "type": "json_schema",
                                    "json_schema": {
                                        "name": "cir_proposal",
                                        "schema": cir_schema,
                                    },
                                }
                            else:
                                payload["grammar"] = {"type": "json_schema", "value": cir_schema}
                        code, resp = http_json(f"http://127.0.0.1:{port}/v1/chat/completions", payload, timeout=25.0)
                        if code == 200 and isinstance(resp, dict):
                            choices = resp.get("choices") or []
                            if choices:
                                msg = choices[0].get("message") or {}
                                raw_out = msg.get("content") or ""
                            usage = resp.get("usage") or {}
                            ptok = usage.get("prompt_tokens")
                            ctok = usage.get("completion_tokens")
                        else:
                            err = f"http_{code}: {str(resp)[:240]}"

                    lat_ms = (time.monotonic() - t0) * 1000.0
                    update_peaks(proc.pid)
                    drafts.append({
                        "cluster_id": case["cluster_id"],
                        "model_id": model_id,
                        "decoding_mode": dec_mode,
                        "raw_output": raw_out,
                        "latency_ms": round(lat_ms, 3),
                        "prompt_tokens": ptok,
                        "completion_tokens": ctok,
                        "error": err,
                    })

                out_file = out_dir / f"drafts_{model_id}_{dec_mode}.json"
                draft_doc = {
                    "schema": "violet-x35-frozen-drafts-v1",
                    "split": split,
                    "model_id": model_id,
                    "decoding_mode": dec_mode,
                    "drafts": drafts,
                }
                raw_bytes = (json.dumps(draft_doc, indent=2) + "\n").encode("utf-8")
                out_file.write_bytes(raw_bytes)
                outputs_meta[dec_mode] = {
                    "path": str(out_file),
                    "sha256": sha256(raw_bytes).hexdigest(),
                    "count": len(drafts),
                    "errors": sum(1 for d in drafts if d["error"] is not None),
                    "mean_latency_ms": round(sum(d["latency_ms"] for d in drafts) / len(drafts), 3),
                }

            return {
                "model_id": model_id,
                "split": split,
                "engine": manifest["runtime"]["engine"],
                "constrained_style": "llama_json_schema" if is_llama else constrained_style,
                "cold_load_ms": round(cold_load_ms, 2),
                "peak_vram_bytes": peak_vram,
                "peak_ram_bytes": peak_rss,
                "outputs": outputs_meta,
            }
        finally:
            stop_server_cleanly(proc, cg_dir)
            if tmp_toml is not None and tmp_toml.exists():
                try:
                    tmp_toml.unlink()
                except OSError:
                    pass
            if tmp_gguf_dir is not None and tmp_gguf_dir.exists():
                shutil.rmtree(tmp_gguf_dir, ignore_errors=True)


def main() -> int:
    if len(sys.argv) != 3:
        print("usage: invoke_gpu.py <slot> <output_dir>", file=sys.stderr)
        return 2
    slot = sys.argv[1]
    out_dir = Path(sys.argv[2]).resolve()
    out_dir.mkdir(parents=True, exist_ok=True)

    reg = json.loads(GPU_MANIFEST.read_text())
    if slot not in reg["slots"]:
        raise ValueError(f"unsupported X-35 GPU slot: {slot}")

    cg_dir = current_cgroup_dir()
    if slot == "confirm":
        if not NOMINATION_PATH.is_file():
            raise ValueError(f"missing dev nomination file: {NOMINATION_PATH}")
        nom = json.loads(NOMINATION_PATH.read_text())
        nominated_id = nom["nominated_model_id"]
        if nominated_id not in reg["manifests"]:
            raise ValueError(f"nominated model not in pinned manifests: {nominated_id}")
        split = "confirm"
        models_to_run = [nominated_id]
        if nominated_id != "qwen2.5-coder-0.5b-instruct":
            models_to_run.append("qwen2.5-coder-0.5b-instruct")
    else:
        split, mid = SLOT_TO_MODEL[slot]
        models_to_run = [mid]

    prompts_path = PROMPTS_DIR / f"prompts_{split}.json"
    if not prompts_path.is_file():
        raise ValueError(f"missing exported public prompts: {prompts_path}")
    prompts_raw = prompts_path.read_bytes()
    prompts_sha = sha256(prompts_raw).hexdigest()
    expected_prompts_sha = reg["prompts_sha256"][split]
    if prompts_sha != expected_prompts_sha:
        raise ValueError(f"prompts_{split}.json sha256 mismatch: {prompts_sha} != {expected_prompts_sha}")
    prompts_data = json.loads(prompts_raw)

    runs = []
    for mid in models_to_run:
        m_info = reg["manifests"][mid]
        m_path = ROOT / m_info["path"]
        eng_key = m_info["engine"]
        eng_sha = reg["engines"][eng_key]["sha256"]
        res = run_single_model(m_path, m_info["sha256"], eng_sha, prompts_data, out_dir, cg_dir)
        runs.append(res)

    receipt = {
        "schema": "violet-x35-gpu-slot-receipt-v1",
        "slot": slot,
        "split": split,
        "prompts_sha256": prompts_sha,
        "runs": runs,
    }
    (out_dir / "receipt.json").write_text(json.dumps(receipt, indent=2) + "\n")
    print(json.dumps(receipt, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
