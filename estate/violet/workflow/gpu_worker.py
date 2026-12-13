"""GPU admission, observation and evidence for the shared Violet service."""
from contextlib import contextmanager
from hashlib import file_digest, sha256
import json
import os
from pathlib import Path
import re
import resource
import subprocess
import sys
import time

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
PROBE = ROOT / "experiments/X-00/probe"
DEFAULT_TOOLKIT = Path.home() / ".cache/violet/cuda-13.5"
SYSTEM_TOOLKIT = Path("/usr/local/cuda-13.5")
BINARY = PROBE / "target/debug/violet-gpu-probe"
CUBIN = PROBE / "sm86.cubin"
HELPER = Path("/usr/local/libexec/violet-gpu-limit")
OBSERVER = "violet-gpu-observer.service"
OBSERVER_RAM = 64 * 1024 * 1024
BDF = "00000000:01:00.0"
KEY = f"nvidia/{BDF}/vidmem"
MIB = 1 << 20
DESKTOP_RESERVE = 2048 * MIB
GPU_OVERHEAD_MARGIN = 16 * MIB
X50_INFERENCE_FREE = 4800 * MIB
TEMPORAL_SLOT = "nextgqa-temporal"
TEMPORAL_OUTPUT = Path("/data/violet/x30-nextgqa-intake/temporal-v1/gpu")
DIRECTED_SLOT = "nextgqa-directed"
MOTION_ROOT = Path("/data/violet/x30-nextgqa-intake/motion-v1")
OBJECT_MOTION_ROOT = Path("/data/violet/x30-learned-object-motion-v1")
NAMED_MOTION_ROOT = Path("/data/violet/x30-named-object-motion-v1")
REFERRING_ROOT = Path("/data/violet/x30-referring-expression-v1")
RANKING_ROOT = Path("/data/violet/x30-referring-rank-v1")
DAVIS_ROOT = Path("/data/violet/x30-davis-handoff-v1")
CREATOR_ROOT = Path("/data/violet/x30-creator-transfer-v1")
CROP_ROOT = Path("/data/violet/x30-small-object-crop-v1")
X35_ROOT = Path("/data/violet/x35-runs")
X37_ROOT = Path("/data/violet/x37-runs")
X39_ROOT = Path("/data/violet/x39-runs")
X41_ROOT = Path("/data/violet/x41-runs")
X43_ROOT = Path("/data/violet/x43-runs")
X44_SCREEN_ROOT = Path("/data/violet/x44-screen")
X44_STUDY_ROOT = Path("/data/violet/x44-runs")
X45_STUDY_ROOT = Path("/data/violet/x45-runs")
X46_STUDY_ROOT = Path("/data/violet/x46-runs")
X50_RUN_ROOT = Path("/data/violet/x50-runs")
X50_MODELS = Path("/data/violet/models")
X50_CHECKPOINT = Path("/data/violet/x47-runs/train-v5/final")
X50_TOOLKIT = Path.home() / ".cache/violet/fedora-44-r620-cu135/native/usr/local/cuda-13.5"
DIRECTED_OUTPUT = Path("/data/violet/x30-nextgqa-intake/directed-v1/gpu")

X50_SLOTS = {
    "smoke": (1, range(1, 9), "2", "4"),
    "qualification": (1, range(64, 129), "32", "16"),
    "diagnostic": (6, range(22, 23), "32", "16"),
}


def digest(path):
    with Path(path).open("rb") as stream:
        return file_digest(stream, "sha256").hexdigest()


def runner_digest():
    # Bind both entry points and the controls admission module.
    files = (HERE / "run-cpu", Path(__file__), HERE / "gpu_x50_controls.py")
    return sha256("".join(digest(path) for path in files).encode()).hexdigest()


def command(args):
    result = subprocess.run(args, capture_output=True, text=True, timeout=25)
    if result.returncode:
        raise ValueError((result.stderr or result.stdout).strip() or f"{args[0]} exited {result.returncode}")
    return result.stdout.strip()


def device():
    out = command(["/usr/bin/nvidia-smi", "-i", BDF, "--query-gpu=uuid,pci.bus_id,driver_version",
                   "--format=csv,noheader,nounits"])
    uuid, bdf, driver = [v.strip() for v in out.split(",")]
    if bdf.lower() != BDF or not re.fullmatch(r"GPU-[0-9a-fA-F-]{36}", uuid):
        raise ValueError("GPU identity differs from the Violet workstation")
    return dict(uuid=uuid, bdf=BDF, driver=driver)


def charge(leaf, what="dmem.current"):
    amounts = dict(line.split() for line in (leaf / what).read_text().splitlines())
    value = amounts.get(KEY)
    if value is None:
        raise ValueError(f"{KEY} missing in {what}")
    return int(value)


def numeric_limits(reply, cap):
    values = {}
    for field in ("hard", "soft"):
        match = re.search(rf"^\s*{field}(?: memory)? limit\s*:\s*(\d+)\s*MiB\s*$",
                          reply, re.IGNORECASE | re.MULTILINE)
        if not match:
            raise ValueError(f"NVIDIA did not return a numeric {field} limit: {reply}")
        values[field] = int(match[1])
    if values != {"hard": cap, "soft": 0}:
        raise ValueError(f"NVIDIA returned unexpected limits {values}")


def worker_leaf():
    uid = os.getuid()
    return Path(f"/sys/fs/cgroup/user.slice/user-{uid}.slice/user@{uid}.service"
                "/violet.slice/violet-research.service")


def toolkit_path(path=None):
    configured = os.getenv("VIOLET_CUDA_HOME")
    return (path or (Path(configured) if configured else None)
            or (DEFAULT_TOOLKIT if DEFAULT_TOOLKIT.is_dir() else SYSTEM_TOOLKIT)).resolve()


def toolkit_identity(toolkit):
    if not (toolkit / "bin/nvcc").is_file() or not (toolkit / "lib64/libnvrtc.so").is_file():
        raise ValueError(f"missing CUDA SDK at {toolkit}; set VIOLET_CUDA_HOME or pass --toolkit")
    version = json.loads((toolkit / "version.json").read_text())["cuda"]["version"]
    label = {"13.5.0": "13.5", "13.4.3": "13.4.3"}.get(version)
    if label is None:
        raise ValueError(f"unsupported CUDA SDK {version}")
    return dict(toolkit_version=label, nvrtc_sha256=digest(toolkit / "lib64/libnvrtc.so"))


def helper_identity():
    meta = HELPER.stat() if HELPER.is_file() else None
    checksum = digest(HELPER) if meta and meta.st_uid == 0 and not meta.st_mode & 0o022 else None
    if checksum != digest(HERE / "gpu-host/limit"):
        raise ValueError('one-time Fedora setup required: sudo ./workflow/gpu-host/install "$(id -u)"')
    return checksum


def hardware_identity(cap):
    return dict(**device(), hard_mib=cap, helper_sha256=helper_identity(),
                observer_sha256=digest(PROBE / "observer.py"))


def probe_identity():
    return dict(probe_binary_sha256=digest(BINARY), cubin_sha256=digest(CUBIN))


def identify(leaf, record):
    if leaf != worker_leaf():
        raise ValueError(f"unexpected GPU worker cgroup {leaf}")
    info = record["gpu"] = hardware_identity(record["hard_mib"])
    info.update(probe_identity())
    return info


def configure(leaf, record):
    cap, info = record["hard_mib"], record["gpu"]
    result = json.loads(command(["/usr/bin/sudo", "-n", str(HELPER), str(cap)]))
    inode = leaf.stat().st_ino
    if result != {"cgroup": record["cgroup"], "inode": inode, "bdf": BDF, "hard_mib": cap}:
        raise ValueError("privileged setter confirmed a different worker")
    reply = command(["/usr/bin/nvidia-smi", "memory-limits", "--get", "--namespace", str(leaf), "-i", BDF])
    numeric_limits(reply, cap)
    hard, soft = charge(leaf, "dmem.max"), charge(leaf, "dmem.min")
    if hard != cap * MIB or hard > record["policy"]["vram_bytes"] or soft != 0:
        raise ValueError("kernel GPU limits differ from the policy")
    initial = charge(leaf)
    if initial != 0:
        raise ValueError("fresh worker already owns GPU memory")
    info.update(hard_bytes=hard, soft_bytes=soft, initial_bytes=initial, cgroup_inode=inode,
                limit_readback=reply, sampled_peak_bytes=initial)


def gate_identity(record):
    fields = ("boot_id", "kernel", "cgroup", "policy_sha256", "runner_sha256")
    return {**{key: record[key] for key in fields}, **record["gpu"]}


def verify_gate(record, path, *, x50_inference=False):
    if not path or not Path(path).is_file():
        raise ValueError("a verified X-00 gate is required for GPU research")
    gate = json.loads(Path(path).read_text())
    expected = gate_identity(record)
    profile = "x50-inference" if x50_inference else None
    if (not isinstance(gate, dict) or gate.get("status") != "qualified"
            or gate.get("qualification_profile") != profile
            or any(gate.get(k) != v for k, v in expected.items())):
        raise ValueError("gate belongs to a different boot, worker, device or executable")
    command([sys.executable, "-B", str(PROBE / "qualify.py"), str(Path(path).parent), path, "--check-existing"])
    record["gpu"]["gate_sha256"] = digest(path)


@contextmanager
def observe(record, scratch):
    """Run a separately RAM-bounded physical GPU observer outside the capped leaf."""
    socket = scratch / "observer.sock"
    policy, gpu = record["policy"], record["gpu"]
    command(["systemd-run", "--user", "--quiet", "--collect", f"--unit={OBSERVER}",
             "--slice=violet.slice", "-p", "BindsTo=violet-research.service",
             "-p", f"MemoryMax={OBSERVER_RAM}", "-p", "MemorySwapMax=0",
             "-p", f"CPUWeight={policy['cpu_weight']}", "-p", f"IOWeight={policy['io_weight']}",
             "-p", f"Nice={policy['nice']}", "-p", "IOSchedulingClass=idle",
             sys.executable, "-B", str(PROBE / "observer.py"), str(socket), gpu["uuid"], BDF])
    try:
        for _ in range(100):
            if socket.is_socket():
                break
            time.sleep(0.05)
        else:
            raise ValueError("physical GPU observer did not start")
        group = command(["systemctl", "--user", "show", OBSERVER, "--value", "-p", "ControlGroup"])
        origin = Path("/sys/fs/cgroup") / group.lstrip("/")
        if (not group or origin != Path("/sys/fs/cgroup" + record["cgroup"]).with_name(OBSERVER)
                or not 0 < int((origin / "memory.max").read_text()) <= OBSERVER_RAM
                or int((origin / "memory.swap.max").read_text()) != 0):
            raise ValueError("observer did not inherit the reserved host memory budget")
        gpu.update(observer_cgroup=group, observer_ram_bytes=OBSERVER_RAM)
        try:
            yield str(socket)
        finally:
            gpu["observer_peak_bytes"] = int((origin / "memory.peak").read_text())
    finally:
        command(["systemctl", "--user", "stop", OBSERVER])


def reviewed_bytes(path):
    revision_path = "HEAD:" + path.relative_to(ROOT).as_posix()
    try:
        tracked = subprocess.check_output(["git", "-C", ROOT, "show", revision_path], stderr=subprocess.DEVNULL)
    except subprocess.CalledProcessError as error:
        raise ValueError(f"GPU input is not committed: {path.name}") from error
    if path.read_bytes() != tracked:
        raise ValueError(f"GPU input differs from the committed version: {path.name}")
    return tracked


def vision_manifest(profile):
    return ROOT / "experiments/X-31/gpu" / f"{profile}.json"


def admit_vision(record, manifest):
    directory = manifest.parent
    pilot = manifest == vision_manifest("pilot")
    launcher = directory / ("pilot.py" if pilot else "film.py")
    python = Path(sys.executable).resolve(strict=True)
    args = record["command"]
    accepted = {"cuda"} if pilot else {"mit", "kurzgesagt", "3blue1brown", "veritasium",
                                      TEMPORAL_SLOT, DIRECTED_SLOT}
    if (args[:-1] != [str(python), "-I", "-B", str(launcher)] or args[-1] not in accepted
            or record.get("physical_cores") != 4):
        raise ValueError("X-31 vision requires its exact reviewed invocation on four physical CPU cores")
    sources = [launcher, directory / "vision.py", manifest,
               ROOT / "experiments/X-30/media/media.py", ROOT / "experiments/X-30/media/inference.py",
               ROOT / "experiments/local-benchmarks/run.py"]
    if not pilot:
        sources.extend([directory / "pilot.py", directory / "pilot.json", directory / "film-policy.json",
                        ROOT / "experiments/X-31/publisher/sources.json",
                        ROOT / "experiments/X-31/publisher/vision-handoff.py"])
    fingerprints = {str(path.relative_to(ROOT)): sha256(reviewed_bytes(path)).hexdigest() for path in sources}
    if args[-1] == DIRECTED_SLOT:
        registration_path = vision_manifest(DIRECTED_SLOT)
        registration_raw = reviewed_bytes(registration_path)
        registration = json.loads(registration_raw)
        if (not isinstance(registration, dict)
                or set(registration) != {"schema", "projection_sha256", "request_count"}
                or registration["schema"] != "violet-nextgqa-directed-gpu-registration-v1"
                or not isinstance(registration["projection_sha256"], str)
                or not re.fullmatch(r"[0-9a-f]{64}", registration["projection_sha256"])
                or type(registration["request_count"]) is not int or registration["request_count"] != 56):
            raise ValueError("invalid directed vision registration")
        registration_sha256 = sha256(registration_raw).hexdigest()
        fingerprints[str(registration_path.relative_to(ROOT))] = registration_sha256
        record["gpu"].update(experiment="x30-nextgqa-directed-v1", vision_output=str(DIRECTED_OUTPUT),
                             vision_registration_sha256=registration_sha256,
                             vision_projection_sha256=registration["projection_sha256"])
    record["gpu"].update(profile="x31-smolvlm-development" if pilot else "x31-smolvlm-film",
                         source_sha256=fingerprints, vision_host_python_sha256=digest(python))
    if not pilot:
        record["gpu"]["film_slot"] = args[-1]
    if args[-1] == TEMPORAL_SLOT:
        record["gpu"].update(experiment="x30-nextgqa-temporal-v1", vision_output=str(TEMPORAL_OUTPUT))


def admit_candidate(record):
    manifest = Path(record["build_receipt"]).resolve(strict=True)
    if manifest in (vision_manifest("pilot"), vision_manifest("film")):
        admit_vision(record, manifest)
        return
    if manifest == motion_manifest():
        admit_motion_video(record, manifest)
        return
    if manifest == object_motion_manifest():
        admit_object_motion(record, manifest)
        return
    if manifest == named_motion_manifest():
        admit_named_motion(record, manifest)
        return
    if manifest in (referring_manifest(), ranking_manifest("proposals"), ranking_manifest("rank"),
                    video_handoff_manifest("davis", "detector"), video_handoff_manifest("creator", "detector")):
        admit_referring(record, manifest)
        return
    if manifest in tuple(video_handoff_manifest(study, "tracker") for study in ("davis", "creator", "crop")):
        admit_handoff_tracker(record, manifest)
        return
    if manifest == x35_manifest():
        admit_x35(record, manifest)
        return
    if manifest == x37_manifest():
        admit_x37(record, manifest)
        return
    if manifest == x39_manifest():
        admit_x39(record, manifest)
        return
    if manifest == x41_manifest():
        admit_x41(record, manifest)
        return
    if manifest == x43_manifest():
        admit_x43(record, manifest)
        return
    if manifest == x44_screen_manifest():
        admit_x44_screen(record, manifest)
        return
    if manifest == x44_study_manifest():
        admit_x44_study(record, manifest)
        return
    if manifest == x45_study_manifest():
        admit_x45_study(record, manifest)
        return
    if manifest == x46_study_manifest():
        admit_x46_study(record, manifest)
        return
    if manifest == x50_manifest():
        admit_x50(record, manifest)
        return
    if manifest == x50_controls_manifest():
        from gpu_x50_controls import admit
        admit(record, manifest)
        return
    args = record["command"]
    parity = ROOT / "experiments/X-01/runs"
    models = ROOT / "experiments/model-comparisons/runs"
    gpu = record["gpu"]
    if (parity in manifest.parents and manifest.parent.name in ("burn", "candle")
            and len(args) == 1
            and manifest.parent.parent.name.startswith("cuda-" + gpu["toolkit_version"] + "-build-")):
        binary_name = "violet-x01-" + manifest.parent.name
    elif manifest.parent.parent.parent == models and manifest.parent.name == "build" and len(args) == 2:
        binary_name = "violet-model-study"
        config_arg = Path(args[1])
        config = config_arg.resolve(strict=True)
        if (not config_arg.is_absolute() or config.parent != manifest.parent.parent / "configs"
                or config.suffix != ".json"):
            raise ValueError("model study requires exactly one committed campaign configuration")
        gpu["config_sha256"] = sha256(reviewed_bytes(config)).hexdigest()
    else:
        raise ValueError("GPU execution requires a reviewed Violet binary and its matching invocation")
    if manifest.name != "binary.sha256":
        raise ValueError("GPU execution requires a binary.sha256 build receipt")
    binary = Path(args[0]).resolve(strict=True)
    fields = reviewed_bytes(manifest).split(maxsplit=1)
    checksum = digest(binary)
    if not fields or fields[0] != checksum.encode() or binary.name != binary_name:
        raise ValueError("candidate differs from the committed build")
    components = manifest.with_name("toolkit-components.sha256")
    reference = reviewed_bytes(components)
    if not reference.strip():
        raise ValueError("CUDA component manifest is empty")
    for line in reference.decode().splitlines():
        fingerprint, rel = line.split()
        if (not re.fullmatch(r"(bin/nvcc|lib64/lib[A-Za-z0-9._-]+)", rel)
                or digest(Path(record["toolkit"]) / rel) != fingerprint):
            raise ValueError(f"runtime toolkit does not match the build component {rel}")
    gpu.update(candidate_sha256=checksum, build_receipt=str(manifest.relative_to(ROOT)),
               components_sha256=sha256(reference).hexdigest())


def motion_manifest():
    return ROOT / "experiments/X-30/media/motion-observer/gpu.json"


def object_motion_manifest():
    return ROOT / "experiments/X-30/media/object-motion/learned/gpu.json"


def named_motion_manifest():
    return ROOT / "experiments/X-30/media/object-motion/named/gpu.json"


def referring_manifest():
    return ROOT / "experiments/X-30/media/object-motion/referring/gpu.json"


def ranking_manifest(stage):
    return ROOT / "experiments/X-30/media/object-motion/ranking" / f"{stage}-gpu.json"


def video_handoff_manifest(study, stage):
    return ROOT / "experiments/X-30/media/object-motion" / study / f"{stage}-gpu.json"


def x35_manifest():
    return ROOT / "experiments/X-35/gpu.json"


def x37_manifest():
    return ROOT / "experiments/X-37/gpu.json"


def x39_manifest():
    return ROOT / "experiments/X-39/gpu.json"


def x41_manifest():
    return ROOT / "experiments/X-41/gpu.json"


def x43_manifest():
    return ROOT / "experiments/X-43/gpu.json"


def x44_screen_manifest():
    return ROOT / "experiments/X-44/gpu.json"


def x44_study_manifest():
    return ROOT / "experiments/X-44/study_gpu.json"


def x45_study_manifest():
    return ROOT / "experiments/X-45/study_gpu.json"


def x46_study_manifest():
    return ROOT / "experiments/X-46/study_gpu.json"


def x50_manifest():
    return HERE / "x50-gpu.json"


def x50_controls_manifest():
    return HERE / "x50-controls-gpu.json"


def uses_x50_inference_gate(manifest):
    return manifest in (x50_manifest(), x50_controls_manifest())


def is_x50_profile(gpu):
    return gpu.get("profile") in ("x50-blade-rehearsal", "x50-blade-controls")


def _verify_study_checkpoints(checkpoints, representations, study_label):
    """Validate and digest safetensors, train_receipt.json, and Q8_0 UQFF artifacts."""
    checkpoint_hashes, uqff_hashes = {}, {}
    ckpt_keys = {
        "dir", "weights_sha256", "train_receipt_sha256",
        "uqff_file", "uqff_sha256", "representation",
    }
    for ckpt_id, ckpt in checkpoints.items():
        if (not isinstance(ckpt, dict)
                or set(ckpt) != ckpt_keys
                or not isinstance(ckpt["dir"], str)
                or not isinstance(ckpt["uqff_file"], str)
                or ckpt["representation"] not in representations
                or any(not isinstance(ckpt[k], str) or not re.fullmatch(r"[0-9a-f]{64}", ckpt[k])
                       for k in ("weights_sha256", "train_receipt_sha256", "uqff_sha256"))):
            raise ValueError(f"invalid {study_label} study checkpoint entry: {ckpt_id}")
        if digest(Path(ckpt["dir"]) / "model.safetensors") != ckpt["weights_sha256"]:
            raise ValueError(f"{study_label} study checkpoint weights differ from registration: {ckpt_id}")
        if digest(Path(ckpt["dir"]) / "train_receipt.json") != ckpt["train_receipt_sha256"]:
            raise ValueError(f"{study_label} study checkpoint train_receipt differs from registration: {ckpt_id}")
        if digest(Path(ckpt["uqff_file"])) != ckpt["uqff_sha256"]:
            raise ValueError(f"{study_label} study checkpoint UQFF differs from registration: {ckpt_id}")
        checkpoint_hashes[ckpt_id] = ckpt["weights_sha256"]
        uqff_hashes[ckpt_id] = ckpt["uqff_sha256"]
    return checkpoint_hashes, uqff_hashes


def _verify_study_engines(engines, study_label):
    """Validate registered inference engine binaries and SHA-256 digests."""
    for engine_name, eng in engines.items():
        if (not isinstance(eng, dict) or set(eng) != {"binary", "sha256"}
                or not isinstance(eng["binary"], str)
                or not isinstance(eng["sha256"], str) or not re.fullmatch(r"[0-9a-f]{64}", eng["sha256"])):
            raise ValueError(f"invalid {study_label} study engine entry: {engine_name}")
        if digest(Path(eng["binary"])) != eng["sha256"]:
            raise ValueError(f"{study_label} study engine binary differs from registration: {engine_name}")


def _admit_leonardo_study(record, manifest, *, study_label, schema, study_root, slot_re,
                          representations, prompt_keys_fn, nomination_stages,
                          nomination_filename, profile_name, slot_field, stage_field,
                          nomination_field):
    """Admit a reviewed Leonardo study manifest with slot, artifact, and nomination custody checks."""
    raw = reviewed_bytes(manifest)
    profile = json.loads(raw)
    required_keys = {
        "schema", "slots", "binary", "binary_sha256",
        "prompts_paths", "prompts_sha256", "checkpoints", "engines",
    }
    if (not isinstance(profile, dict)
            or set(profile) != required_keys
            or profile["schema"] != schema
            or not isinstance(profile["slots"], list) or not profile["slots"]
            or any(not isinstance(s, str) or not slot_re.fullmatch(s) for s in profile["slots"])
            or not isinstance(profile["binary"], str)
            or not isinstance(profile["binary_sha256"], str)
            or not re.fullmatch(r"[0-9a-f]{64}", profile["binary_sha256"])
            or not isinstance(profile["prompts_paths"], dict) or not profile["prompts_paths"]
            or any(not isinstance(k, str) or not isinstance(v, str)
                   for k, v in profile["prompts_paths"].items())
            or not isinstance(profile["prompts_sha256"], dict)
            or set(profile["prompts_sha256"]) != set(profile["prompts_paths"])
            or any(not isinstance(v, str) or not re.fullmatch(r"[0-9a-f]{64}", v)
                   for v in profile["prompts_sha256"].values())
            or not isinstance(profile["checkpoints"], dict) or not profile["checkpoints"]
            or not isinstance(profile["engines"], dict) or "mistralrs-v0.9.5" not in profile["engines"]):
        raise ValueError(f"invalid {study_label} study registration")
    binary = Path(profile["binary"]).resolve(strict=True)
    if digest(binary) != profile["binary_sha256"]:
        raise ValueError(f"{study_label} study Rust binary differs from the committed registration")
    args = record["command"]
    slot = args[2] if len(args) == 4 else None
    if slot not in profile["slots"]:
        raise ValueError(
            f"{study_label} study requires its exact reviewed Rust binary invocation on four physical CPU cores"
        )
    match = slot_re.fullmatch(slot)
    stage, arm_id = match.group(1), match.group(2)
    if arm_id not in profile["checkpoints"]:
        raise ValueError(f"{study_label} study slot checkpoint missing from registration: {arm_id}")
    output = study_root / slot
    expected = [str(binary), "run-slot", slot, str(output)]
    if args != expected or record.get("physical_cores") != 4:
        raise ValueError(
            f"{study_label} study requires its exact reviewed Rust binary invocation on four physical CPU cores"
        )
    checkpoint_hashes, uqff_hashes = _verify_study_checkpoints(
        profile["checkpoints"], representations, study_label
    )
    rep = profile["checkpoints"][arm_id]["representation"]
    needed_keys = prompt_keys_fn(stage, rep)
    for key in needed_keys:
        if key not in profile["prompts_paths"] or key not in profile["prompts_sha256"]:
            raise ValueError(f"{study_label} study missing required prompt key for slot `{slot}`: {key}")
        if digest(Path(profile["prompts_paths"][key])) != profile["prompts_sha256"][key]:
            raise ValueError(f"{study_label} study prompts input differs from registration: {key}")
    nomination_sha256 = None
    if stage in nomination_stages:
        nom_path = study_root / nomination_filename
        if not nom_path.is_file():
            raise ValueError(f"{study_label} study pre-confirm nomination gate missing: {nom_path}")
        nomination_sha256 = digest(nom_path)
    fingerprints = {
        str(path.relative_to(ROOT)): sha256(reviewed_bytes(path)).hexdigest()
        for path in (manifest, manifest.with_name("protocol.md"))
    }
    _verify_study_engines(profile["engines"], study_label)
    used_prompts = {k: profile["prompts_sha256"][k] for k in needed_keys}
    record["gpu"].update({
        "profile": profile_name,
        slot_field: slot,
        stage_field: stage,
        "candidate_sha256": profile["binary_sha256"],
        "checkpoint_sha256": checkpoint_hashes,
        "checkpoint_uqff_sha256": uqff_hashes,
        "vision_output": str(output),
        "source_sha256": fingerprints,
        "vision_registration_sha256": sha256(raw).hexdigest(),
        "vision_projection_sha256": sha256(
            json.dumps(used_prompts, sort_keys=True).encode()
        ).hexdigest(),
    })
    if nomination_sha256 is not None:
        record["gpu"][nomination_field] = nomination_sha256


def admit_x44_study(record, manifest):
    _admit_leonardo_study(
        record,
        manifest,
        study_label="X-44",
        schema="violet-x44-study-rust-gpu-v1",
        study_root=X44_STUDY_ROOT,
        slot_re=re.compile(r"^x44-study-(calib|confirm256|legacy-confirm)-([A-Za-z0-9._-]+)$"),
        representations=("direct_dnf", "surface_ir"),
        prompt_keys_fn=lambda stage, rep: (
            (f"calib_lexical_{rep}", f"calib_hybrid_{rep}") if stage == "calib"
            else (f"confirm256_lexical_{rep}", f"confirm256_hybrid_{rep}") if stage == "confirm256"
            else (f"legacy_confirm_{rep}",)
        ),
        nomination_stages=("confirm256", "legacy-confirm"),
        nomination_filename="x44_confirm_nomination.json",
        profile_name="x44-study",
        slot_field="x44_study_slot",
        stage_field="x44_study_stage",
        nomination_field="x44_nomination_sha256",
    )


def admit_x45_study(record, manifest):
    """Admit a Study X-45 Blade GPU evaluation slot under study_gpu.json custody."""
    _admit_leonardo_study(
        record,
        manifest,
        study_label="X-45",
        schema="violet-x45-study-rust-gpu-v1",
        study_root=X45_STUDY_ROOT,
        slot_re=re.compile(
            r"^x45-study-(trainfit|trainholdout|calib|confirm256|legacy-confirm|sansio-train|sansio-holdout)"
            r"-([A-Za-z0-9._-]+)$"
        ),
        representations=("direct_dnf", "compact_sir"),
        prompt_keys_fn=lambda stage, rep: _X45_STAGE_PROMPTS[stage](rep),
        nomination_stages=("confirm256", "legacy-confirm", "sansio-holdout"),
        nomination_filename="x45_confirm_nomination.json",
        profile_name="x45-study",
        slot_field="x45_study_slot",
        stage_field="x45_study_stage",
        nomination_field="x45_nomination_sha256",
    )


def admit_x46_study(record, manifest):
    """Admit a Study X-46 eval-ladder run under experiments/X-46/study_gpu.json custody."""
    raw = reviewed_bytes(manifest)
    profile = json.loads(raw)
    req_keys = {
        "schema", "binary", "binary_sha256",
        "nomination_path", "nomination_sha256", "splits", "engines",
    }
    if (not isinstance(profile, dict)
            or set(profile) != req_keys
            or profile["schema"] != "violet-x46-study-rust-gpu-v1"
            or not isinstance(profile["binary"], str)
            or not isinstance(profile["nomination_path"], str)
            or not isinstance(profile["splits"], dict) or not profile["splits"]
            or not isinstance(profile["engines"], dict) or not profile["engines"]
            or any(not isinstance(profile[k], str) or not re.fullmatch(r"[0-9a-f]{64}", profile[k])
                   for k in ("binary_sha256", "nomination_sha256"))):
        raise ValueError("invalid X-46 study registration")
    binary = Path(profile["binary"]).resolve(strict=True)
    if digest(binary) != profile["binary_sha256"]:
        raise ValueError("X-46 study Rust binary differs from the committed registration")
    nom_path = Path(profile["nomination_path"]).resolve(strict=True)
    if digest(nom_path) != profile["nomination_sha256"]:
        raise ValueError("X-46 study nomination gate differs from registration")
    _verify_study_engines(profile["engines"], "X-46")

    args = record["command"]
    matched_split = None
    if len(args) == 7 and args[:3] == [str(binary), "run-eval-ladder", "--manifest"] and args[4] == "--out-dir" and args[6] == "--report-run":
        for split_name, cfg in profile["splits"].items():
            if (isinstance(cfg, dict) and set(cfg) == {"manifest_path", "manifest_sha256"}
                    and isinstance(cfg["manifest_path"], str)
                    and isinstance(cfg["manifest_sha256"], str)
                    and re.fullmatch(r"[0-9a-f]{64}", cfg["manifest_sha256"])
                    and args[3] == cfg["manifest_path"]
                    and args[5] == str(X46_STUDY_ROOT / "ladder" / split_name)):
                matched_split = (split_name, cfg)
                break
    if matched_split is None or record.get("physical_cores") != 4:
        raise ValueError("X-46 study requires its exact reviewed run-eval-ladder invocation on four physical CPU cores")
    split_name, split_cfg = matched_split
    split_manifest = Path(split_cfg["manifest_path"]).resolve(strict=True)
    if digest(split_manifest) != split_cfg["manifest_sha256"]:
        raise ValueError(f"X-46 split manifest differs from registration: {split_name}")
    fingerprints = {
        str(path.relative_to(ROOT)): sha256(reviewed_bytes(path)).hexdigest()
        for path in (manifest, manifest.with_name("protocol.md"))
    }
    record["gpu"].update({
        "profile": "x46-study",
        "x46_split": split_name,
        "vision_output": str(X46_STUDY_ROOT / "ladder" / split_name),
        "candidate_sha256": profile["binary_sha256"],
        "source_sha256": fingerprints,
        "vision_registration_sha256": sha256(raw).hexdigest(),
        "vision_projection_sha256": split_cfg["manifest_sha256"],
        "x45_nomination_sha256": profile["nomination_sha256"],
    })


def x50_model_files():
    return {
        "modernbert_config": X50_MODELS / "modernbert-base/config.json",
        "modernbert_tokenizer": X50_MODELS / "modernbert-base/tokenizer.json",
        "modernbert_weights": X50_MODELS / "modernbert-base/model.safetensors",
        "qwen_config": X50_MODELS / "qwen2.5-coder-1.5b-instruct/config.json",
        "qwen_generation_config": X50_MODELS / "qwen2.5-coder-1.5b-instruct/generation_config.json",
        "qwen_tokenizer": X50_MODELS / "qwen2.5-coder-1.5b-instruct/tokenizer.json",
        "qwen_weights": X50_MODELS / "qwen2.5-coder-1.5b-instruct/model.safetensors",
        "v5_manifest": X50_CHECKPOINT / "manifest.json",
        "v5_weights": X50_CHECKPOINT / "model.safetensors",
    }


def x50_pins(pins, inputs):
    if not isinstance(pins, dict) or set(pins) != set(inputs):
        raise ValueError("invalid X-50 artifact registration")
    for name, path in inputs.items():
        if (not isinstance(pins[name], str) or not re.fullmatch(r"[0-9a-f]{64}", pins[name])
                or path.resolve(strict=True) != path or not path.is_file()
                or digest(path) != pins[name]):
            raise ValueError(f"X-50 artifact differs from registration: {name}")


def x50_read_json(path, max_bytes):
    with path.open("rb") as stream:
        raw = stream.read(max_bytes + 1)
    if len(raw) > max_bytes:
        raise ValueError(f"X-50 JSON exceeds byte limit: {path.name}")
    data = json.loads(raw)
    if not isinstance(data, dict):
        raise ValueError(f"X-50 expects an object: {path.name}")
    return data


def admit_x50(record, manifest):
    raw = reviewed_bytes(manifest)
    profile = json.loads(raw)
    if (not isinstance(profile, dict)
            or set(profile) != {"schema", "revisions", "artifacts", "models", "fixtures"}
            or profile["schema"] != "violet-x50-blade-rehearsal-v1"
            or not isinstance(profile["revisions"], dict)
            or set(profile["revisions"]) != {"barb", "metron"}
            or any(not isinstance(rev, str) or not re.fullmatch(r"[0-9a-f]{40}", rev)
                   for rev in profile["revisions"].values())
            or not isinstance(profile["fixtures"], dict)
            or not 0 < len(profile["fixtures"]) <= len(X50_SLOTS)
            or set(profile["fixtures"]) - X50_SLOTS.keys()):
        raise ValueError("invalid X-50 study registration")
    toolkit = Path(record["toolkit"]).resolve(strict=True)
    if toolkit != DEFAULT_TOOLKIT.resolve(strict=True):
        raise ValueError("X-50 requires the qualified Blade CUDA SDK")
    components = ("lib64/libnvrtc.so", "nvvm/libdevice/libdevice.10.bc")
    if any(digest(toolkit / rel) != digest(X50_TOOLKIT / rel) for rel in components):
        raise ValueError("X-50 CUDA_PATH differs from the qualified SDK")
    if record.get("hard_mib") != 3584:
        raise ValueError("X-50 requires the 3,584 MiB X-00 GPU envelope")

    binary = X50_RUN_ROOT / "bin/barb-infer"
    verifier = X50_RUN_ROOT / "bin/metron-agent"
    args = record["command"]
    if not args or record.get("physical_cores") != 4:
        raise ValueError("X-50 requires its exact reviewed invocation on four physical CPU cores")
    output = Path(args[-1])
    run_id = output.parent.name
    if (output != X50_RUN_ROOT / "rehearsals" / run_id / "reply.json"
            or not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._-]{0,95}", run_id)
            or output.resolve() != output or output.exists()):
        raise ValueError("X-50 requires a fresh registered rehearsal output path")

    for slot, fixture_sha in profile["fixtures"].items():
        fixture = X50_RUN_ROOT / "inputs" / f"{slot}.json"
        scenario_count, permitted_turns, depth, tokens = X50_SLOTS[slot]
        models = [
            "--modernbert-dir", str(X50_MODELS / "modernbert-base"),
            "--qwen-dir", str(X50_MODELS / "qwen2.5-coder-1.5b-instruct"),
            "--checkpoint", str(X50_CHECKPOINT),
        ]
        expected = [
            str(binary), "--backend", "cuda", "--accelerator", "blade",
            "--eval-conversations", str(fixture), *models, "--metron-verifier", str(verifier),
            "--deliberation-steps", depth, "--freeform-max-tokens", tokens, "--out", str(output),
        ]
        if args != expected:
            continue
        x50_pins(profile["artifacts"], {
            "barb_infer": binary, "metron_agent": verifier,
            "libdevice": X50_TOOLKIT / "nvvm/libdevice/libdevice.10.bc",
        })
        if not os.access(binary, os.X_OK) or not os.access(verifier, os.X_OK):
            raise ValueError("X-50 binaries must be executable")
        x50_pins({"public_fixture": fixture_sha}, {"public_fixture": fixture})
        x50_pins(profile["models"], x50_model_files())
        suite = x50_read_json(fixture, 256 * 1024).get("scenarios")
        if not isinstance(suite, list) or len(suite) != scenario_count:
            raise ValueError("X-50 fixture differs from the registered scenario envelope")
        if any(not isinstance(s, dict) or not isinstance(s.get("turns"), list)
               or not s["turns"] or any(not isinstance(t, str) or not t.strip() for t in s["turns"])
               for s in suite):
            raise ValueError("X-50 fixture contains invalid turns")
        turns = sum(len(s["turns"]) for s in suite)
        if turns not in permitted_turns:
            raise ValueError("X-50 fixture differs from the registered turn envelope")
        record["gpu"].update(
            profile="x50-blade-rehearsal", x50_slot=slot, x50_output=str(output),
            x50_scenarios=scenario_count, x50_turns=turns, x50_source_revisions=profile["revisions"],
            x50_model_sha256=profile["models"],
            x50_artifact_sha256=profile["artifacts"], x50_fixture_sha256=fixture_sha,
            x50_registration_sha256=sha256(raw).hexdigest(), x50_cuda_path=str(X50_TOOLKIT),
        )
        return
    raise ValueError("X-50 requires its exact reviewed invocation on four physical CPU cores")


def finish_x50(gpu, leaf):
    # The kernel high-water mark includes short-lived allocations between samples.
    peak = charge(leaf, "dmem.peak")
    # Linux wait accounting records the high-water RSS of the largest waited child.
    # Previous setup children are included, so this bounds the foreground BARB process.
    rss = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss * 1024
    swap = int((leaf / "memory.swap.peak").read_text())
    gpu.update(x50_dmem_peak_bytes=peak, x50_dmem_peak_source="dmem.peak",
               x50_child_rss_peak_bound_bytes=rss, x50_child_rss_peak_source="RUSAGE_CHILDREN",
               x50_swap_peak_bytes=swap)
    if not 0 < peak <= 3072 * MIB or peak < gpu["sampled_peak_bytes"]:
        raise ValueError("X-50 failed the 3,072 MiB kernel VRAM peak bound")
    if not 0 < rss <= 3584 * MIB:
        raise ValueError("X-50 failed the 3,584 MiB child RSS peak bound")
    if swap != 0:
        raise ValueError("X-50 observed non-zero cgroup swap usage")


def verify_x50_output(gpu):
    path = Path(gpu["x50_output"])
    if path.resolve(strict=True) != path:
        raise ValueError("X-50 rehearsal output path changed")
    result = x50_read_json(path, 16 * MIB)
    gpu["x50_output_sha256"] = digest(path)
    if (result.get("scenario_count") != gpu["x50_scenarios"]
            or result.get("total_turns") != gpu["x50_turns"]
            or result.get("error_turns") != 0
            or result.get("max_kv_growth_bytes") != 0):
        raise ValueError("X-50 rehearsal did not complete its registered turns with zero logical KV growth")
    if gpu.get("x50_slot") == "qualification":
        verify_x50_qualification_traces(gpu, result)


def verify_x50_qualification_traces(gpu, result):
    scenarios = result.get("scenarios")
    if (not isinstance(scenarios, list) or len(scenarios) != 1
            or not isinstance(scenarios[0], dict)):
        raise ValueError("X-50 resource qualification requires one continuous session")
    turns = scenarios[0].get("turns")
    if not isinstance(turns, list) or len(turns) != gpu["x50_turns"] or len(turns) < 64:
        raise ValueError("X-50 resource qualification requires contiguous turn evidence")

    sessions, ring_sizes = set(), set()
    memory_revision, max_titans, max_pool = 0, 0, 0
    for revision, turn in enumerate(turns, 1):
        if not isinstance(turn, dict):
            raise ValueError("X-50 resource qualification has an invalid turn trace")
        trace = turn.get("trace")
        if (turn.get("error") is not None or turn.get("recurrence_steps") != 32
                or turn.get("kv_growth_bytes") != 0 or not isinstance(trace, dict)
                or trace.get("turn_revision") != revision):
            raise ValueError("X-50 resource qualification has an invalid turn trace")
        session, ring = trace.get("session_id"), trace.get("kv_ring_bytes")
        titans, current = trace.get("titans_bytes"), trace.get("titans_revision")
        prompt = turn.get("user_prompt")
        typed_update = (isinstance(prompt, str) and prompt.startswith(("/remember ", "/correct "))
                        and trace.get("route") == "direct")
        checked_update = (trace.get("route") == "verify"
                          and isinstance(trace.get("checked_proposal_digest"), str))
        if (not isinstance(session, str) or not session or type(ring) is not int or ring <= 0
                or type(titans) is not int or not 0 < titans <= 32 * MIB
                or type(current) is not int or current != memory_revision + (typed_update or checked_update)):
            raise ValueError("X-50 resource qualification has invalid KV or Titans evidence")
        sessions.add(session)
        ring_sizes.add(ring)
        memory_revision = current
        max_titans = max(max_titans, titans)
        for name in ("allocator_before", "allocator_after_recurrence", "allocator_after_turn"):
            reading = trace.get(name)
            keys = ("bytes_in_use", "bytes_reserved", "allocations")
            if (not isinstance(reading, dict) or any(type(reading.get(key)) is not int
                    or reading[key] < 0 for key in keys)
                    or reading["bytes_in_use"] > reading["bytes_reserved"]):
                raise ValueError("X-50 resource qualification requires live CUDA allocator samples")
            max_pool = max(max_pool, reading["bytes_reserved"])
    if len(sessions) != 1 or len(ring_sizes) != 1 or memory_revision == 0:
        raise ValueError("X-50 resource qualification did not prove fixed KV and live Titans")
    gpu.update(x50_titans_final_revision=memory_revision, x50_titans_peak_bytes=max_titans,
               x50_kv_ring_bytes=ring_sizes.pop(), x50_sampled_pool_reserved_peak_bytes=max_pool)


def admit_x44_screen(record, manifest):
    raw = reviewed_bytes(manifest)
    profile = json.loads(raw)
    required_keys = {
        "schema", "slots", "binary", "binary_sha256",
        "prompts_paths", "prompts_sha256", "checkpoints", "engines",
    }
    prompt_keys = {
        "canonical", "alpha_direct_panel_a", "alpha_direct_panel_b",
        "alpha_bound", "raw",
    }
    if (not isinstance(profile, dict)
            or set(profile) != required_keys
            or profile["schema"] != "violet-x44-screen-rust-gpu-v1"
            or not isinstance(profile["slots"], list) or not profile["slots"]
            or any(not isinstance(slot, str) or not re.fullmatch(r"x44-screen-[A-Za-z0-9._-]+", slot)
                   for slot in profile["slots"])
            or not isinstance(profile["binary"], str)
            or not isinstance(profile["binary_sha256"], str)
            or not re.fullmatch(r"[0-9a-f]{64}", profile["binary_sha256"])
            or not isinstance(profile["prompts_paths"], dict) or set(profile["prompts_paths"]) != prompt_keys
            or any(not isinstance(v, str) for v in profile["prompts_paths"].values())
            or not isinstance(profile["prompts_sha256"], dict) or set(profile["prompts_sha256"]) != prompt_keys
            or any(not isinstance(v, str) or not re.fullmatch(r"[0-9a-f]{64}", v)
                   for v in profile["prompts_sha256"].values())
            or not isinstance(profile["checkpoints"], dict) or not profile["checkpoints"]
            or not isinstance(profile["engines"], dict) or "mistralrs-v0.9.5" not in profile["engines"]):
        raise ValueError("invalid X-44-Screen registration")
    binary = Path(profile["binary"]).resolve(strict=True)
    if digest(binary) != profile["binary_sha256"]:
        raise ValueError("X-44-Screen Rust binary differs from the committed registration")
    args = record["command"]
    slot = args[2] if len(args) == 4 else None
    if slot not in profile["slots"]:
        raise ValueError("X-44-Screen requires its exact reviewed Rust binary invocation on four physical CPU cores")
    arm_id = slot.removeprefix("x44-screen-")
    if arm_id not in profile["checkpoints"]:
        raise ValueError(f"X-44-Screen slot checkpoint missing from registration: {arm_id}")
    output = X44_SCREEN_ROOT / slot
    expected = [str(binary), "run-slot", slot, str(output)]
    if args != expected or record.get("physical_cores") != 4:
        raise ValueError("X-44-Screen requires its exact reviewed Rust binary invocation on four physical CPU cores")
    for view_key in sorted(prompt_keys):
        prompts_path = Path(profile["prompts_paths"][view_key])
        if digest(prompts_path) != profile["prompts_sha256"][view_key]:
            raise ValueError(f"X-44-Screen prompts input differs from registration: {view_key}")
    fingerprints = {
        str(path.relative_to(ROOT)): sha256(reviewed_bytes(path)).hexdigest()
        for path in (manifest, manifest.with_name("screen-protocol.md"))
    }
    checkpoint_hashes, uqff_hashes = {}, {}
    ckpt_keys = {"dir", "weights_sha256", "train_receipt_sha256", "uqff_file", "uqff_sha256", "run_menu3"}
    for ckpt_id, ckpt in profile["checkpoints"].items():
        if (not isinstance(ckpt, dict)
                or set(ckpt) != ckpt_keys
                or not isinstance(ckpt["dir"], str)
                or not isinstance(ckpt["uqff_file"], str)
                or type(ckpt["run_menu3"]) is not bool
                or any(not isinstance(ckpt[k], str) or not re.fullmatch(r"[0-9a-f]{64}", ckpt[k])
                       for k in ("weights_sha256", "train_receipt_sha256", "uqff_sha256"))):
            raise ValueError(f"invalid X-44-Screen checkpoint entry: {ckpt_id}")
        if digest(Path(ckpt["dir"]) / "model.safetensors") != ckpt["weights_sha256"]:
            raise ValueError(f"X-44-Screen checkpoint weights differ from registration: {ckpt_id}")
        if digest(Path(ckpt["dir"]) / "train_receipt.json") != ckpt["train_receipt_sha256"]:
            raise ValueError(f"X-44-Screen checkpoint train_receipt differs from registration: {ckpt_id}")
        if digest(Path(ckpt["uqff_file"])) != ckpt["uqff_sha256"]:
            raise ValueError(f"X-44-Screen checkpoint UQFF differs from registration: {ckpt_id}")
        checkpoint_hashes[ckpt_id] = ckpt["weights_sha256"]
        uqff_hashes[ckpt_id] = ckpt["uqff_sha256"]
    for engine_name, eng in profile["engines"].items():
        if (not isinstance(eng, dict) or set(eng) != {"binary", "sha256"}
                or not isinstance(eng["binary"], str)
                or not isinstance(eng["sha256"], str) or not re.fullmatch(r"[0-9a-f]{64}", eng["sha256"])):
            raise ValueError(f"invalid X-44-Screen engine entry: {engine_name}")
        if digest(Path(eng["binary"])) != eng["sha256"]:
            raise ValueError(f"X-44-Screen engine binary differs from registration: {engine_name}")
    record["gpu"].update(
        profile="x44-screen",
        x44_screen_slot=slot,
        candidate_sha256=profile["binary_sha256"],
        checkpoint_sha256=checkpoint_hashes,
        checkpoint_uqff_sha256=uqff_hashes,
        vision_output=str(output),
        source_sha256=fingerprints,
        vision_registration_sha256=sha256(raw).hexdigest(),
        vision_projection_sha256=sha256(
            json.dumps(profile["prompts_sha256"], sort_keys=True).encode()
        ).hexdigest(),
    )


def admit_x43(record, manifest):
    raw = reviewed_bytes(manifest)
    profile = json.loads(raw)
    required_keys = {
        "schema", "slots", "binary", "binary_sha256",
        "prompts_paths", "prompts_sha256", "train_flywheel_v3_sha256",
        "colab_checkpoints", "engines",
    }
    prompt_keys = {"legacy_dev", "x41_dev", "x41_confirm", "legacy_confirm"}
    if (not isinstance(profile, dict)
            or set(profile) != required_keys
            or profile["schema"] != "violet-x43-colab-eval-rust-gpu-v1"
            or not isinstance(profile["slots"], list) or not profile["slots"]
            or any(not isinstance(slot, str) or not re.fullmatch(r"[A-Za-z0-9._-]+", slot) for slot in profile["slots"])
            or not isinstance(profile["binary"], str)
            or not isinstance(profile["binary_sha256"], str)
            or not re.fullmatch(r"[0-9a-f]{64}", profile["binary_sha256"])
            or not isinstance(profile["prompts_paths"], dict) or set(profile["prompts_paths"]) != prompt_keys
            or not isinstance(profile["prompts_sha256"], dict) or set(profile["prompts_sha256"]) != prompt_keys
            or any(not isinstance(v, str) or not re.fullmatch(r"[0-9a-f]{64}", v)
                   for v in (*profile["prompts_sha256"].values(), profile["train_flywheel_v3_sha256"]))
            or not isinstance(profile["colab_checkpoints"], dict) or not profile["colab_checkpoints"]
            or not isinstance(profile["engines"], dict) or not profile["engines"]):
        raise ValueError("invalid X-43 Colab eval registration")
    binary = Path(profile["binary"]).resolve(strict=True)
    if digest(binary) != profile["binary_sha256"]:
        raise ValueError("X-43 Rust binary differs from the committed registration")
    args = record["command"]
    slot = args[2] if len(args) == 4 else None
    if slot not in profile["slots"]:
        raise ValueError("X-43 Colab eval requires its exact reviewed Rust binary invocation on four physical CPU cores")
    output = X43_ROOT / slot
    expected = [str(binary), "run-slot", slot, str(output)]
    if args != expected or record.get("physical_cores") != 4:
        raise ValueError("X-43 Colab eval requires its exact reviewed Rust binary invocation on four physical CPU cores")
    split_key = ("x41_confirm" if slot.startswith("x43-x41-confirm-")
                 else "x41_dev" if slot.startswith("x43-x41-dev-")
                 else "legacy_confirm" if slot.startswith("x43-legacy-confirm-")
                 else "legacy_dev" if slot.startswith("x43-legacy-dev-")
                 else None)
    if split_key is None:
        raise ValueError(f"unrecognized X-43 slot prefix: {slot}")
    prompts_path = Path(profile["prompts_paths"][split_key])
    if digest(prompts_path) != profile["prompts_sha256"][split_key]:
        raise ValueError("X-43 prompts input differs from the committed registration")
    if digest(X43_ROOT / "train_flywheel_v3.json") != profile["train_flywheel_v3_sha256"]:
        raise ValueError("X-43 train flywheel v3 input differs from the committed registration")
    fingerprints = {
        str(path.relative_to(ROOT)): sha256(reviewed_bytes(path)).hexdigest()
        for path in (manifest, manifest.with_name("protocol.md"))
    }
    checkpoint_hashes, uqff_hashes = {}, {}
    for ckpt_id, ckpt in profile["colab_checkpoints"].items():
        if (not isinstance(ckpt, dict)
                or set(ckpt) != {"dir", "weights_sha256", "train_receipt_sha256", "uqff_file", "uqff_sha256"}
                or any(not isinstance(ckpt[k], str) or not re.fullmatch(r"[0-9a-f]{64}", ckpt[k])
                       for k in ("weights_sha256", "train_receipt_sha256", "uqff_sha256"))):
            raise ValueError(f"invalid X-43 Colab checkpoint entry: {ckpt_id}")
        if digest(Path(ckpt["dir"]) / "model.safetensors") != ckpt["weights_sha256"]:
            raise ValueError(f"X-43 Colab checkpoint weights differ from registration: {ckpt_id}")
        if digest(Path(ckpt["uqff_file"])) != ckpt["uqff_sha256"]:
            raise ValueError(f"X-43 Colab checkpoint UQFF differs from registration: {ckpt_id}")
        checkpoint_hashes[ckpt_id] = ckpt["weights_sha256"]
        uqff_hashes[ckpt_id] = ckpt["uqff_sha256"]
    for engine_name, eng in profile["engines"].items():
        if (not isinstance(eng, dict) or set(eng) != {"binary", "sha256"}
                or not isinstance(eng["sha256"], str) or not re.fullmatch(r"[0-9a-f]{64}", eng["sha256"])):
            raise ValueError(f"invalid X-43 engine entry: {engine_name}")
        if digest(Path(eng["binary"])) != eng["sha256"]:
            raise ValueError(f"X-43 engine binary differs from registration: {engine_name}")
    record["gpu"].update(
        profile="x43-colab-eval",
        x43_slot=slot,
        candidate_sha256=profile["binary_sha256"],
        colab_checkpoint_sha256=checkpoint_hashes,
        colab_checkpoint_uqff_sha256=uqff_hashes,
        vision_output=str(output),
        source_sha256=fingerprints,
        vision_registration_sha256=sha256(raw).hexdigest(),
        vision_projection_sha256=profile["prompts_sha256"][split_key],
    )


def admit_x41(record, manifest):
    raw = reviewed_bytes(manifest)
    profile = json.loads(raw)
    required_keys = {
        "schema", "slots", "binary", "binary_sha256",
        "deadline_ms", "max_seqs", "prefix_cache_n", "kv_tokens",
        "engine_bin", "engine_sha256", "model_id", "model_dir",
        "merged_weights_sha256", "uqff_file", "uqff_sha256",
        "prompts_paths", "prompts_sha256",
    }
    hex_keys = ("binary_sha256", "engine_sha256", "merged_weights_sha256", "uqff_sha256")
    prompt_keys = {"x41_dev", "x41_confirm", "legacy_dev"}
    if (not isinstance(profile, dict)
            or set(profile) != required_keys
            or profile["schema"] != "violet-x41-menu-gpu-v1"
            or not isinstance(profile["slots"], list) or not profile["slots"]
            or any(not isinstance(slot, str) or not re.fullmatch(r"[A-Za-z0-9._-]+", slot) for slot in profile["slots"])
            or any(type(profile[k]) is not int or profile[k] < 0 for k in ("deadline_ms", "max_seqs", "prefix_cache_n", "kv_tokens"))
            or any(not isinstance(profile[k], str) for k in ("binary", "engine_bin", "model_id", "model_dir", "uqff_file"))
            or any(not isinstance(profile[k], str) or not re.fullmatch(r"[0-9a-f]{64}", profile[k]) for k in hex_keys)
            or not isinstance(profile["prompts_paths"], dict) or set(profile["prompts_paths"]) != prompt_keys
            or not isinstance(profile["prompts_sha256"], dict) or set(profile["prompts_sha256"]) != prompt_keys
            or any(not isinstance(v, str) or not re.fullmatch(r"[0-9a-f]{64}", v) for v in profile["prompts_sha256"].values())):
        raise ValueError("invalid X-41 menu registration")
    binary = Path(profile["binary"]).resolve(strict=True)
    if digest(binary) != profile["binary_sha256"]:
        raise ValueError("X-41 Rust binary differs from the committed registration")
    args = record["command"]
    slot = args[2] if len(args) == 4 else None
    if slot not in profile["slots"]:
        raise ValueError("X-41 requires its exact reviewed Rust binary invocation on four physical CPU cores")
    output = X41_ROOT / slot
    expected = [str(binary), "run-slot", slot, str(output)]
    if args != expected or record.get("physical_cores") != 4:
        raise ValueError("X-41 requires its exact reviewed Rust binary invocation on four physical CPU cores")
    prompts_key = "legacy_dev" if slot == "x41-legacy-dev" else ("x41_confirm" if slot == "x41-confirm" else "x41_dev")
    prompts_path = Path(profile["prompts_paths"][prompts_key])
    if digest(prompts_path) != profile["prompts_sha256"][prompts_key]:
        raise ValueError("X-41 prompts input differs from the committed registration")
    if digest(Path(profile["engine_bin"])) != profile["engine_sha256"]:
        raise ValueError("X-41 engine binary differs from registration")
    if digest(Path(profile["model_dir"]) / "model.safetensors") != profile["merged_weights_sha256"]:
        raise ValueError("X-41 model weights differ from registration")
    if digest(Path(profile["uqff_file"])) != profile["uqff_sha256"]:
        raise ValueError("X-41 UQFF file differs from registration")
    fingerprints = {
        str(path.relative_to(ROOT)): sha256(reviewed_bytes(path)).hexdigest()
        for path in (manifest, manifest.with_name("protocol.md"))
    }
    record["gpu"].update(
        profile="x41-menu",
        x41_slot=slot,
        candidate_sha256=profile["binary_sha256"],
        uqff_sha256=profile["uqff_sha256"],
        weights_sha256=profile["merged_weights_sha256"],
        vision_output=str(output),
        source_sha256=fingerprints,
        vision_registration_sha256=sha256(raw).hexdigest(),
        vision_projection_sha256=profile["prompts_sha256"][prompts_key],
    )


def admit_x39(record, manifest):
    raw = reviewed_bytes(manifest)
    profile = json.loads(raw)
    required_keys = {"schema", "slots", "binary", "binary_sha256",
                     "prompts_sha256", "train_flywheel_v2_sha256", "colab_checkpoints", "engines"}
    if (not isinstance(profile, dict)
            or set(profile) != required_keys
            or profile["schema"] != "violet-x39-colab-eval-rust-gpu-v1"
            or not isinstance(profile["slots"], list) or not profile["slots"]
            or any(not isinstance(slot, str) or not re.fullmatch(r"[A-Za-z0-9._-]+", slot) for slot in profile["slots"])
            or not isinstance(profile["binary"], str)
            or not isinstance(profile["binary_sha256"], str)
            or not re.fullmatch(r"[0-9a-f]{64}", profile["binary_sha256"])
            or not isinstance(profile["prompts_sha256"], dict)
            or set(profile["prompts_sha256"]) != {"dev", "confirm"}
            or any(not isinstance(v, str) or not re.fullmatch(r"[0-9a-f]{64}", v)
                   for v in (*profile["prompts_sha256"].values(), profile["train_flywheel_v2_sha256"]))
            or not isinstance(profile["colab_checkpoints"], dict) or not profile["colab_checkpoints"]
            or not isinstance(profile["engines"], dict) or not profile["engines"]):
        raise ValueError("invalid X-39 Colab eval registration")
    binary = Path(profile["binary"]).resolve(strict=True)
    if digest(binary) != profile["binary_sha256"]:
        raise ValueError("X-39 Rust binary differs from the committed registration")
    args = record["command"]
    slot = args[2] if len(args) == 4 else None
    if slot not in profile["slots"]:
        raise ValueError("X-39 Colab eval requires its exact reviewed Rust binary invocation on four physical CPU cores")
    output = X39_ROOT / slot
    expected = [str(binary), "run-slot", slot, str(output)]
    if args != expected or record.get("physical_cores") != 4:
        raise ValueError("X-39 Colab eval requires its exact reviewed Rust binary invocation on four physical CPU cores")
    split = "confirm" if slot == "confirm-x39" else "dev"
    prompts_path = X35_ROOT / f"prompts_{split}.json"
    if digest(prompts_path) != profile["prompts_sha256"][split]:
        raise ValueError("X-39 prompts input differs from the committed registration")
    if digest(X39_ROOT / "train_flywheel_v2.json") != profile["train_flywheel_v2_sha256"]:
        raise ValueError("X-39 train flywheel v2 input differs from the committed registration")
    fingerprints = {
        str(path.relative_to(ROOT)): sha256(reviewed_bytes(path)).hexdigest()
        for path in (manifest, manifest.with_name("protocol.md"))
    }
    checkpoint_hashes = {}
    uqff_hashes = {}
    allowed_ckpt_keys = {"dir", "weights_sha256", "train_receipt_sha256",
                         "in_situ_quant", "uqff_file", "uqff_sha256"}
    for ckpt_id, ckpt in profile["colab_checkpoints"].items():
        if (not isinstance(ckpt, dict)
                or not {"dir", "weights_sha256", "train_receipt_sha256"}.issubset(ckpt)
                or not set(ckpt).issubset(allowed_ckpt_keys)
                or (("uqff_file" in ckpt) != ("uqff_sha256" in ckpt))
                or not isinstance(ckpt["dir"], str)
                or any(not isinstance(ckpt[k], str) or not re.fullmatch(r"[0-9a-f]{64}", ckpt[k])
                       for k in ("weights_sha256", "train_receipt_sha256"))):
            raise ValueError(f"invalid X-39 Colab checkpoint entry: {ckpt_id}")
        weights = Path(ckpt["dir"]) / "model.safetensors"
        if digest(weights) != ckpt["weights_sha256"]:
            raise ValueError(f"X-39 Colab checkpoint weights differ from registration: {ckpt_id}")
        checkpoint_hashes[ckpt_id] = ckpt["weights_sha256"]
        if "uqff_file" in ckpt:
            if (not isinstance(ckpt["uqff_file"], str) or not isinstance(ckpt["uqff_sha256"], str)
                    or not re.fullmatch(r"[0-9a-f]{64}", ckpt["uqff_sha256"])):
                raise ValueError(f"invalid X-39 Colab UQFF entry: {ckpt_id}")
            if digest(Path(ckpt["uqff_file"])) != ckpt["uqff_sha256"]:
                raise ValueError(f"X-39 Colab checkpoint UQFF differs from registration: {ckpt_id}")
            uqff_hashes[ckpt_id] = ckpt["uqff_sha256"]
    for engine_name, eng in profile["engines"].items():
        if (not isinstance(eng, dict) or set(eng) != {"binary", "sha256"}
                or not isinstance(eng["sha256"], str) or not re.fullmatch(r"[0-9a-f]{64}", eng["sha256"])):
            raise ValueError(f"invalid X-39 engine entry: {engine_name}")
        if digest(Path(eng["binary"])) != eng["sha256"]:
            raise ValueError(f"X-39 engine binary differs from registration: {engine_name}")
    record["gpu"].update(
        profile="x39-colab-eval",
        x39_slot=slot,
        candidate_sha256=profile["binary_sha256"],
        colab_checkpoint_sha256=checkpoint_hashes,
        colab_checkpoint_uqff_sha256=uqff_hashes,
        vision_output=str(output),
        source_sha256=fingerprints,
        vision_registration_sha256=sha256(raw).hexdigest(),
        vision_projection_sha256=profile["prompts_sha256"][split],
    )


def admit_x37(record, manifest):
    raw = reviewed_bytes(manifest)
    profile = json.loads(raw)
    required_keys = {"schema", "slots", "binary", "binary_sha256",
                     "prompts_sha256", "train_flywheel_sha256", "engines", "manifests"}
    if (not isinstance(profile, dict)
            or set(profile) != required_keys
            or profile["schema"] != "violet-x37-flywheel-rust-gpu-v1"
            or not isinstance(profile["slots"], list) or not profile["slots"]
            or any(not isinstance(slot, str) or not re.fullmatch(r"[A-Za-z0-9._-]+", slot) for slot in profile["slots"])
            or not isinstance(profile["binary"], str)
            or not isinstance(profile["binary_sha256"], str)
            or not re.fullmatch(r"[0-9a-f]{64}", profile["binary_sha256"])
            or not isinstance(profile["prompts_sha256"], dict)
            or set(profile["prompts_sha256"]) != {"dev", "confirm"}
            or any(not isinstance(v, str) or not re.fullmatch(r"[0-9a-f]{64}", v)
                   for v in (*profile["prompts_sha256"].values(), profile["train_flywheel_sha256"]))
            or not isinstance(profile["engines"], dict) or not profile["engines"]
            or not isinstance(profile["manifests"], dict) or not profile["manifests"]):
        raise ValueError("invalid X-37 flywheel registration")
    binary = Path(profile["binary"]).resolve(strict=True)
    if digest(binary) != profile["binary_sha256"]:
        raise ValueError("X-37 Rust binary differs from the committed registration")
    args = record["command"]
    slot = args[2] if len(args) == 4 else None
    if slot not in profile["slots"]:
        raise ValueError("X-37 flywheel requires its exact reviewed Rust binary invocation on four physical CPU cores")
    output = X37_ROOT / slot
    expected = [str(binary), "run-slot", slot, str(output)]
    if args != expected or record.get("physical_cores") != 4:
        raise ValueError("X-37 flywheel requires its exact reviewed Rust binary invocation on four physical CPU cores")
    if slot == "train-lora":
        if digest(X37_ROOT / "train_flywheel.json") != profile["train_flywheel_sha256"]:
            raise ValueError("X-37 train flywheel input differs from the committed registration")
        projection = profile["train_flywheel_sha256"]
    else:
        split = "confirm" if slot == "confirm" else "dev"
        prompts_path = X35_ROOT / f"prompts_{split}.json"
        if digest(prompts_path) != profile["prompts_sha256"][split]:
            raise ValueError("X-37 prompts input differs from the committed registration")
        projection = profile["prompts_sha256"][split]
    fingerprints = {
        str(path.relative_to(ROOT)): sha256(reviewed_bytes(path)).hexdigest()
        for path in (manifest, manifest.with_name("protocol.md"))
    }
    for model_id, info in profile["manifests"].items():
        if (not isinstance(info, dict) or set(info) != {"path", "sha256", "engine"}
                or not isinstance(info["sha256"], str) or not re.fullmatch(r"[0-9a-f]{64}", info["sha256"])
                or info["engine"] not in profile["engines"]):
            raise ValueError(f"invalid X-37 model entry: {model_id}")
        m_path = ROOT / info["path"]
        m_sha = sha256(reviewed_bytes(m_path)).hexdigest()
        if m_sha != info["sha256"]:
            raise ValueError(f"X-37 model manifest differs from registration: {model_id}")
        fingerprints[str(m_path.relative_to(ROOT))] = m_sha
    for engine_name, eng in profile["engines"].items():
        if (not isinstance(eng, dict) or set(eng) != {"binary", "sha256"}
                or not isinstance(eng["sha256"], str) or not re.fullmatch(r"[0-9a-f]{64}", eng["sha256"])):
            raise ValueError(f"invalid X-37 engine entry: {engine_name}")
        if digest(Path(eng["binary"])) != eng["sha256"]:
            raise ValueError(f"X-37 engine binary differs from registration: {engine_name}")
    record["gpu"].update(
        profile="x37-flywheel",
        x37_slot=slot,
        candidate_sha256=profile["binary_sha256"],
        vision_output=str(output),
        source_sha256=fingerprints,
        vision_registration_sha256=sha256(raw).hexdigest(),
        vision_projection_sha256=projection,
    )


def admit_x35(record, manifest):
    raw = reviewed_bytes(manifest)
    profile = json.loads(raw)
    if (not isinstance(profile, dict)
            or set(profile) != {"schema", "slots", "prompts_sha256", "engines", "manifests"}
            or profile["schema"] != "violet-x35-lexical-gpu-v1"
            or not isinstance(profile["slots"], list) or not profile["slots"]
            or any(not isinstance(slot, str) or not re.fullmatch(r"[A-Za-z0-9._-]+", slot) for slot in profile["slots"])
            or not isinstance(profile["prompts_sha256"], dict)
            or set(profile["prompts_sha256"]) != {"dev", "confirm"}
            or any(not isinstance(v, str) or not re.fullmatch(r"[0-9a-f]{64}", v)
                   for v in profile["prompts_sha256"].values())
            or not isinstance(profile["engines"], dict) or not profile["engines"]
            or not isinstance(profile["manifests"], dict) or not profile["manifests"]):
        raise ValueError("invalid X-35 lexical grounding registration")
    python = Path(sys.executable).resolve(strict=True)
    launcher = manifest.with_name("invoke_gpu.py")
    args = record["command"]
    slot = args[4] if len(args) == 6 else None
    if slot not in profile["slots"]:
        raise ValueError("X-35 lexical grounding requires its exact reviewed invocation on four physical CPU cores")
    output = X35_ROOT / slot
    expected = [str(python), "-I", "-B", str(launcher), slot, str(output)]
    if args != expected or record.get("physical_cores") != 4:
        raise ValueError("X-35 lexical grounding requires its exact reviewed invocation on four physical CPU cores")
    split = "confirm" if slot == "confirm" else "dev"
    prompts_path = X35_ROOT / f"prompts_{split}.json"
    if digest(prompts_path) != profile["prompts_sha256"][split]:
        raise ValueError("X-35 prompts input differs from the committed registration")
    fingerprints = {
        str(path.relative_to(ROOT)): sha256(reviewed_bytes(path)).hexdigest()
        for path in (manifest, launcher, manifest.with_name("protocol.md"))
    }
    for model_id, info in profile["manifests"].items():
        if (not isinstance(info, dict) or set(info) != {"path", "sha256", "engine"}
                or not isinstance(info["sha256"], str) or not re.fullmatch(r"[0-9a-f]{64}", info["sha256"])
                or info["engine"] not in profile["engines"]):
            raise ValueError(f"invalid X-35 model entry: {model_id}")
        m_path = ROOT / info["path"]
        m_sha = sha256(reviewed_bytes(m_path)).hexdigest()
        if m_sha != info["sha256"]:
            raise ValueError(f"X-35 model manifest differs from registration: {model_id}")
        fingerprints[str(m_path.relative_to(ROOT))] = m_sha
    for engine_name, eng in profile["engines"].items():
        if (not isinstance(eng, dict) or set(eng) != {"binary", "sha256"}
                or not isinstance(eng["sha256"], str) or not re.fullmatch(r"[0-9a-f]{64}", eng["sha256"])):
            raise ValueError(f"invalid X-35 engine entry: {engine_name}")
        if digest(Path(eng["binary"])) != eng["sha256"]:
            raise ValueError(f"X-35 engine binary differs from registration: {engine_name}")
    record["gpu"].update(
        profile="x35-lexical-grounding",
        x35_slot=slot,
        vision_output=str(output),
        source_sha256=fingerprints,
        vision_host_python_sha256=digest(python),
        vision_registration_sha256=sha256(raw).hexdigest(),
        vision_projection_sha256=profile["prompts_sha256"][split],
    )


def admit_referring(record, manifest):
    raw = reviewed_bytes(manifest)
    profile = json.loads(raw)
    rank = manifest == ranking_manifest("rank")
    video_study = next((name for name in ("davis", "creator")
                        if manifest == video_handoff_manifest(name, "detector")), None)
    model_key = "clip_release_sha256" if rank else "detector_release_sha256"
    schema = (f"violet-x30-{video_study}-detector-gpu-v1" if video_study else
              "violet-x30-referring-rank-gpu-v1" if rank else "violet-x30-referring-gpu-v1")
    counts = {"davis": range(48, 73, 4), "creator": (8,)}.get(video_study, (16, 18, 20, 22, 24))
    if (not isinstance(profile, dict)
            or set(profile) != {"schema", model_key, "manifest_sha256", "image_count"}
            or profile["schema"] != schema
            or any(not isinstance(profile[key], str) or not re.fullmatch(r"[0-9a-f]{64}", profile[key])
                   for key in (model_key, "manifest_sha256"))
            or type(profile["image_count"]) is not int
            or profile["image_count"] not in counts):
        raise ValueError("invalid referring expression registration")
    python = Path(sys.executable).resolve(strict=True)
    release = RANKING_ROOT / "release.json" if rank else NAMED_MOTION_ROOT / "checkpoint.release.json"
    detector = referring_manifest().with_name("invoke.py")
    launcher = manifest.with_name("invoke.py") if rank else detector
    if rank:
        projection, output = RANKING_ROOT / "rank-input", RANKING_ROOT / "rank-gpu"
    elif video_study:
        base = {"davis": DAVIS_ROOT, "creator": CREATOR_ROOT}[video_study]
        projection, output = base / "detector-input", base / "detector-gpu"
    elif manifest == ranking_manifest("proposals"):
        projection, output = RANKING_ROOT / "detector-input", RANKING_ROOT / "detector-gpu"
    else:
        projection, output = REFERRING_ROOT / "input", REFERRING_ROOT / "gpu-v1"
    pin, binding = profile[model_key], profile["manifest_sha256"]
    expected = [str(python), "-I", "-B", str(launcher), str(projection), binding, str(release), pin, str(output)]
    if record["command"] != expected or record.get("physical_cores") != 4:
        raise ValueError("referring expression study requires its exact reviewed invocation on four physical CPU cores")
    input_manifest = projection / "manifest.json"
    with input_manifest.open("rb") as stream:
        input_raw = stream.read(64 * 1024 + 1)
    if digest(release) != pin or len(input_raw) > 64 * 1024 or sha256(input_raw).hexdigest() != binding:
        raise ValueError("referring expression inputs differ from the committed registration")
    inputs = json.loads(input_raw)
    input_schema = (f"violet-{video_study}-frame-queries-input-v1" if video_study else
                    "violet-referring-rank-input-v1" if rank else "violet-referring-expression-input-v1")
    if (not isinstance(inputs, dict) or inputs.get("schema") != input_schema
            or not isinstance(inputs.get("cases"), list) or len(inputs["cases"]) != profile["image_count"]):
        raise ValueError("referring expression input count differs from the committed registration")
    named = named_motion_manifest().parent
    learned = object_motion_manifest().parent
    sources = [launcher, launcher.with_name("predict.py"), named / "invoke_detector.py", named / "detect.py",
               learned / "invoke.py", learned / "predict.py", ROOT / "experiments/X-31/gpu/pilot.py",
               vision_manifest("pilot"), ROOT / "experiments/X-30/media/media.py",
               ROOT / "experiments/X-30/media/inference.py", ROOT / "experiments/local-benchmarks/run.py"]
    if rank:
        sources.extend((detector, detector.with_name("predict.py")))
    fingerprints = {str(path.relative_to(ROOT)): sha256(reviewed_bytes(path)).hexdigest() for path in sources}
    lane = (f"x30-{video_study}-detector" if video_study else
            "x30-referring-ranking" if rank else "x30-referring-expression")
    record["gpu"].update(profile=lane, vision_output=str(output),
                         source_sha256=fingerprints, vision_host_python_sha256=digest(python),
                         vision_registration_sha256=sha256(raw).hexdigest(), vision_projection_sha256=binding,
                         referring_image_count=profile["image_count"])


def admit_handoff_tracker(record, manifest):
    raw = reviewed_bytes(manifest)
    profile = json.loads(raw)
    study = manifest.parent.name
    base = {"davis": DAVIS_ROOT, "creator": CREATOR_ROOT, "crop": CROP_ROOT}[study]
    if (not isinstance(profile, dict)
            or set(profile) != {"schema", "checkpoint_sha256", "binding_sha256"}
            or profile["schema"] != f"violet-x30-{study}-tracker-gpu-v1"
            or any(not isinstance(profile[key], str) or not re.fullmatch(r"[0-9a-f]{64}", profile[key])
                   for key in ("checkpoint_sha256", "binding_sha256"))):
        raise ValueError("invalid video handoff tracker registration")
    python = Path(sys.executable).resolve(strict=True)
    launcher = object_motion_manifest().with_name("invoke.py")
    release = OBJECT_MOTION_ROOT / "checkpoint.release.json"
    projection, output = base / "tracker-input", base / "tracker-gpu"
    pin, binding = profile["checkpoint_sha256"], profile["binding_sha256"]
    expected = [str(python), "-I", "-B", str(launcher), str(projection), binding, str(release), pin, str(output)]
    if record["command"] != expected or record.get("physical_cores") != 4:
        raise ValueError("video handoff tracking requires its exact reviewed invocation on four physical CPU cores")
    if digest(release) != pin or digest(projection / "binding.json") != binding:
        raise ValueError("video handoff tracking inputs differ from the committed registration")
    sources = [launcher, launcher.with_name("predict.py"), launcher.with_name("README.md"),
               ROOT / "experiments/X-31/gpu/pilot.py", vision_manifest("pilot"),
               ROOT / "experiments/X-30/media/media.py", ROOT / "experiments/X-30/media/inference.py",
               ROOT / "experiments/local-benchmarks/run.py"]
    fingerprints = {str(path.relative_to(ROOT)): sha256(reviewed_bytes(path)).hexdigest() for path in sources}
    record["gpu"].update(profile=f"x30-{study}-tracker", motion_slot=study, vision_output=str(output),
                         source_sha256=fingerprints, vision_host_python_sha256=digest(python),
                         vision_registration_sha256=sha256(raw).hexdigest(), vision_projection_sha256=binding)


def admit_named_motion(record, manifest):
    raw = reviewed_bytes(manifest)
    profile = json.loads(raw)
    if (not isinstance(profile, dict)
            or set(profile) != {"schema", "detector_release_sha256", "tracker_release_sha256", "slots"}
            or profile["schema"] != "violet-x30-named-motion-gpu-v1"
            or not isinstance(profile["slots"], dict)
            or set(profile["slots"]) not in ({"probe", "main"}, {"probe", "main", "detected", "reference"})
            or any(not isinstance(value, str) or not re.fullmatch(r"[0-9a-f]{64}", value)
                   for value in (profile["detector_release_sha256"], profile["tracker_release_sha256"],
                                 *profile["slots"].values()))):
        raise ValueError("invalid named object motion registration")
    python = Path(sys.executable).resolve(strict=True)
    detector = manifest.with_name("invoke_detector.py")
    tracker = object_motion_manifest().with_name("invoke.py")
    for slot, binding in profile["slots"].items():
        folder = NAMED_MOTION_ROOT / slot
        detection = slot in ("probe", "main")
        launcher = detector if detection else tracker
        release_root = NAMED_MOTION_ROOT if detection else OBJECT_MOTION_ROOT
        release = release_root / "checkpoint.release.json"
        pin = profile["detector_release_sha256" if detection else "tracker_release_sha256"]
        output = folder / "gpu-v1"
        expected = [str(python), "-I", "-B", str(launcher), str(folder / "input"), binding,
                    str(release), pin, str(output)]
        if record["command"] != expected or record.get("physical_cores") != 4:
            continue
        if digest(release) != pin or digest(folder / "input/binding.json") != binding:
            raise ValueError("named object motion inputs differ from the committed registration")
        sources = [tracker, tracker.with_name("predict.py"),
                   ROOT / "experiments/X-31/gpu/pilot.py", vision_manifest("pilot"),
                   ROOT / "experiments/X-30/media/media.py", ROOT / "experiments/X-30/media/inference.py",
                   ROOT / "experiments/local-benchmarks/run.py"]
        if detection:
            sources.extend([detector, detector.with_name("detect.py")])
        fingerprints = {str(path.relative_to(ROOT)): sha256(reviewed_bytes(path)).hexdigest() for path in sources}
        record["gpu"].update(profile="x30-named-object-motion", motion_slot=slot,
                             vision_output=str(output), source_sha256=fingerprints,
                             vision_host_python_sha256=digest(python),
                             vision_registration_sha256=sha256(raw).hexdigest(),
                             vision_projection_sha256=binding)
        return
    raise ValueError("named object motion requires its exact reviewed invocation on four physical CPU cores")


def admit_object_motion(record, manifest):
    registered = reviewed_bytes(manifest)
    profile = json.loads(registered)
    if (not isinstance(profile, dict) or set(profile) != {"schema", "checkpoint_sha256", "slots"}
            or profile["schema"] != "violet-x30-sam2-gpu-registration-v1"
            or not isinstance(profile["slots"], dict) or set(profile["slots"]) != {"probe", "main"}
            or any(not isinstance(value, str) or not re.fullmatch(r"[0-9a-f]{64}", value)
                   for value in (profile["checkpoint_sha256"], *profile["slots"].values()))):
        raise ValueError("invalid SAM 2 tracking registration")
    python = Path(sys.executable).resolve(strict=True)
    launcher = manifest.with_name("invoke.py")
    release = OBJECT_MOTION_ROOT / "checkpoint.release.json"
    if digest(release) != profile["checkpoint_sha256"]:
        raise ValueError("SAM 2 checkpoint release differs from the committed registration")
    for slot, binding in profile["slots"].items():
        folder = OBJECT_MOTION_ROOT / slot
        output = folder / "gpu-v1"
        expected = [str(python), "-I", "-B", str(launcher), str(folder / "input"), binding,
                    str(release), profile["checkpoint_sha256"], str(output)]
        if record["command"] == expected and record.get("physical_cores") == 4:
            if digest(folder / "input/binding.json") != binding:
                raise ValueError("SAM 2 projection binding differs from the committed registration")
            sources = [launcher, launcher.with_name("predict.py"),
                       ROOT / "experiments/X-31/gpu/pilot.py", vision_manifest("pilot"),
                       ROOT / "experiments/X-30/media/media.py", ROOT / "experiments/X-30/media/inference.py",
                       ROOT / "experiments/local-benchmarks/run.py"]
            fingerprints = {str(path.relative_to(ROOT)): sha256(reviewed_bytes(path)).hexdigest()
                            for path in sources}
            record["gpu"].update(profile="x30-learned-object-motion", motion_slot=slot,
                                 vision_output=str(output), source_sha256=fingerprints,
                                 vision_host_python_sha256=digest(python),
                                 vision_registration_sha256=sha256(registered).hexdigest(),
                                 vision_projection_sha256=binding)
            return
    raise ValueError("SAM 2 tracking requires its exact reviewed invocation on four physical CPU cores")


def admit_motion_video(record, manifest):
    launcher = manifest.with_name("invoke.py")
    python = Path(sys.executable).resolve(strict=True)
    args = record["command"]
    registered = reviewed_bytes(manifest)
    profile = json.loads(registered)
    if not isinstance(profile, dict) or not isinstance(profile.get("projections"), dict):
        raise ValueError("invalid X-30 motion registration")
    projections = profile.get("projections", {})
    release = MOTION_ROOT / "checkpoint.release.json"
    hashes = (profile.get("release_sha256"), profile.get("dependencies_sha256"), *projections.values())
    if (profile.get("schema") != "violet-x30-motion-gpu-registration-v1"
            or set(profile) != {"schema", "release_sha256", "dependencies_sha256", "projections"}
            or set(projections) != {"probe", "main"}
            or any(not isinstance(value, str) or not re.fullmatch(r"[0-9a-f]{64}", value) for value in hashes)):
        raise ValueError("invalid X-30 motion registration")
    expected = {}
    for slot, projection in projections.items():
        base = MOTION_ROOT / slot
        command = (str(python), "-I", "-B", str(launcher), str(base / "input"), projection,
                   str(release), profile["release_sha256"], str(base / "gpu-v1"))
        expected[command] = slot
    slot = expected.get(tuple(args))
    if slot is None or record.get("physical_cores") != 4:
        raise ValueError("X-30 motion requires its exact reviewed invocation on four physical CPU cores")
    if digest(MOTION_ROOT / "dependencies/release.json") != profile["dependencies_sha256"]:
        raise ValueError("X-30 motion supplementary libraries differ from the committed registration")
    sources = [launcher, launcher.with_name("predict.py"),
               ROOT / "experiments/X-31/gpu/pilot.py", vision_manifest("pilot"),
               ROOT / "experiments/X-30/media/media.py", ROOT / "experiments/X-30/media/inference.py",
               ROOT / "experiments/local-benchmarks/run.py"]
    fingerprints = {str(path.relative_to(ROOT)): sha256(reviewed_bytes(path)).hexdigest() for path in sources}
    record["gpu"].update(profile="x30-native-motion", motion_slot=slot,
                         vision_output=str(MOTION_ROOT / slot / "gpu-v1"),
                         vision_registration_sha256=sha256(registered).hexdigest(),
                         vision_projection_sha256=projections[slot],
                         source_sha256=fingerprints, vision_host_python_sha256=digest(python))


def execute(record, leaf, receipt, cancel, run_command):
    gpu = identify(leaf, record)
    cap = record["hard_mib"]
    env = os.environ.copy()
    env.update(CUDA_VISIBLE_DEVICES=gpu["uuid"], VIOLET_GPU_UUID=gpu["uuid"],
               VIOLET_GPU_BDF=BDF, VIOLET_GPU_HARD_MIB=str(cap))
    # Use the real driver plus version-selected toolkit libraries. Never search its stubs directory.
    toolkit = Path(record["toolkit"])
    gpu.update(toolkit_identity(toolkit))
    env.update(PATH=f"{toolkit}/bin:" + env["PATH"], LD_LIBRARY_PATH=str(toolkit / "lib64"),
               CUDA_HOME=str(toolkit), CUDARC_CUDA_VERSION="13040",
               VIOLET_X01_TOOLKIT=gpu["toolkit_version"])
    trace = receipt.with_name("probe.jsonl")
    if record["mode"] == "qualification":
        if trace.exists():
            raise ValueError("probe output already exists in this run directory")
    else:
        x50_inference = uses_x50_inference_gate(Path(record["build_receipt"]).resolve())
        verify_gate(record, record["gate"], x50_inference=x50_inference)
        admit_candidate(record)
        if is_x50_profile(gpu):
            env["CUDA_PATH"] = str(X50_TOOLKIT)
        if (gpu.get("profile") == "x50-blade-controls"
                and receipt != Path(gpu["x50_output"]).with_name("worker.json")):
            raise ValueError("X-50 controls requires worker.json alongside the stage output")
        if gpu.get("film_slot") == DIRECTED_SLOT:
            env["VIOLET_DIRECTED_REGISTRATION_SHA256"] = gpu["vision_registration_sha256"]
        physical = command(["/usr/bin/nvidia-smi", "-i", BDF, "--query-gpu=memory.total,memory.free",
                            "--format=csv,noheader,nounits"])
        total, free = (int(v.strip()) * MIB for v in physical.split(","))
        capacity = charge(Path("/sys/fs/cgroup"), "dmem.capacity")
        required = X50_INFERENCE_FREE if x50_inference else cap * MIB + GPU_OVERHEAD_MARGIN + DESKTOP_RESERVE
        if (abs(total - capacity) > 256 * MIB or not required <= free <= min(total, capacity)):
            raise ValueError("insufficient physical GPU headroom for this run")
        gpu.update(free_bytes_before_limit=free, reported_total_bytes=total, kernel_capacity_bytes=capacity)
    if cancel.exists():
        return None, int(cancel.read_text())
    configure(leaf, record)

    def sample():
        usage = charge(leaf)
        gpu["sampled_peak_bytes"] = max(gpu["sampled_peak_bytes"], usage)
        return usage
    record["effective"]["cuda_visible"] = gpu["uuid"]
    x50_result = None
    try:
        if record["mode"] == "qualification":
            env.pop("VIOLET_X00_PROFILE", None)
            if record.get("qualification_profile") == "x50-inference":
                env["VIOLET_X00_PROFILE"] = "x50-inference"
            if record.get("match_bytes") is not None:
                env["VIOLET_GPU_MATCH_BYTES"] = str(record["match_bytes"])
            with observe(record, cancel.parent) as socket, trace.open("xb") as stream:
                env["VIOLET_GPU_OBSERVER"] = socket
                try:
                    return run_command(record["command"], cancel, env=env, stdout=stream, sample=sample)
                finally:
                    stream.flush()
                    gpu["probe_sha256"] = digest(trace)
        result = run_command(record["command"], cancel, env=env, sample=sample)
        if is_x50_profile(gpu):
            x50_result = result
            gpu.update(x50_candidate_exit=result[0], x50_candidate_cancel_signal=result[1])
        if result == (0, None) and gpu.get("film_slot") == TEMPORAL_SLOT:
            gpu["vision_receipt_sha256"] = digest(TEMPORAL_OUTPUT / "receipt.json")
        if result == (0, None) and gpu.get("film_slot") == DIRECTED_SLOT:
            gpu["vision_receipt_sha256"] = digest(DIRECTED_OUTPUT / "receipt.json")
        if result == (0, None) and gpu.get("profile") == "x46-study":
            gpu["vision_receipt_sha256"] = digest(Path(gpu["vision_output"]) / "eval_ladder_receipt.json")
        if result == (0, None) and ("motion_slot" in gpu
                                   or gpu.get("profile") in ("x30-referring-expression", "x30-referring-ranking",
                                                             "x30-davis-detector", "x30-creator-detector",
                                                             "x35-lexical-grounding", "x37-flywheel",
                                                             "x39-colab-eval", "x41-menu", "x43-colab-eval",
                                                             "x44-screen", "x44-study", "x45-study")):
            gpu["vision_receipt_sha256"] = digest(Path(gpu["vision_output"]) / "receipt.json")
        return result
    finally:
        for _ in range(60):
            gpu["final_bytes"] = sample()
            if gpu["final_bytes"] <= gpu["initial_bytes"]:
                break
            time.sleep(0.05)
        else:
            raise ValueError("worker retained device memory after command exit")
        if is_x50_profile(gpu):
            try:
                if x50_result == (0, None):
                    if gpu.get("profile") == "x50-blade-controls":
                        from gpu_x50_controls import verify_output
                        verify_output(gpu)
                    else:
                        verify_x50_output(gpu)
            finally:
                finish_x50(gpu, leaf)
