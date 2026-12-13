"""Check the linked X-00 worker and probe receipts for the six-run matrix."""

import argparse
from hashlib import sha256
import json
from pathlib import Path
import re

MIB = 1 << 20
ABSOLUTE = 4_000_000_000
OPERATING_MIB = 3584
RESERVE = 2048 * MIB
ROUNDING = 16 * MIB
X50_RESERVE = (4800 - OPERATING_MIB - 8) * MIB - ROUNDING
HOST_CAP = 16_000_000_000
OBSERVER_RAM = 64 * MIB
HASH = re.compile(r"[0-9a-f]{64}")
REPO_ROOT = Path(__file__).resolve().parents[3]
IDENTITY = (
    "source_revision", "driver", "uuid", "bdf", "kernel", "boot_id", "cgroup",
    "policy_sha256", "runner_sha256", "helper_sha256", "observer_sha256",
    "probe_binary_sha256", "cubin_sha256", "toolkit_version", "nvrtc_sha256",
)
GPU_TOOLKIT_FIELDS = ("toolkit_version", "nvrtc_sha256")


def demand(condition, message):
    if not condition:
        raise ValueError(message)


def number(value):
    demand(type(value) is int and value >= 0, "expected a nonnegative integer")
    return value


def sha(data):
    return sha256(data).hexdigest()


def entries(events, kind, phases):
    matching = [event for event in events if event["event"] == kind]
    demand([event["phase"] for event in matching] == phases, f"wrong {kind} phase sequence")
    return dict(zip(phases, matching, strict=True))


def probe_checks(events, worker, hard_mib, backend):
    gpu = worker["gpu"]
    profile = worker.get("qualification_profile")
    demand(profile in (None, "x50-inference"), "unknown X-00 qualification profile")
    reserve = X50_RESERVE if profile == "x50-inference" else RESERVE
    hard = hard_mib * MIB
    worker_ram = number(worker["effective"]["effective_ram_bytes"])
    observer_ram = number(gpu["observer_ram_bytes"])
    demand(observer_ram == OBSERVER_RAM and 0 < worker_ram <= HOST_CAP - observer_ram
           and number(gpu.get("observer_peak_bytes", 0)) <= observer_ram,
           "worker and observer RAM limits violate the aggregate host cap")
    allowed = {"start", "sample", "cuda_identity", "allocation_plan",
               "allocation_result", "allocation_commit", "kernel_smoke", "pool", "cleanup", "passed"}
    demand(len(events) >= 2 and all(event["event"] in allowed for event in events), "unexpected probe event")
    start = events[0]
    demand(start["event"] == "start" and start["schema"] == 1 and start["backend"] == backend
           and start["hard_mib"] == hard_mib and start.get("qualification_profile") == profile
           and number(start["pid"]) > 1,
           "invalid probe start")
    ids = [e for e in events if e["event"] == "cuda_identity"]
    demand(len(ids) == 1 and ids[0]["uuid"].lower() == gpu["uuid"].lower()
           and ids[0]["bdf"].lower() == gpu["bdf"].lower()
           and ids[0]["compute_capability"] == "8.6", "CUDA hardware mismatch")
    demand(events[-1] == {"event": "passed"} and events[-2]["event"] == "cleanup"
           and sum(e["event"] in {"start", "cleanup", "passed"} for e in events) == 3,
           "invalid probe completion")
    cleanup = events[-2]
    smokes = [e for e in events if e["event"] == "kernel_smoke"]
    demand([(e["mode"], e["readback"]) for e in smokes] == [
        ("aot_sm86", 0x43), ("nvrtc_compute86", 0x5c)], "kernel read-back failed")
    phases = ["warm", "contrast"] if hard_mib != OPERATING_MIB else ["warm", "operating", "contrast"]
    plans = entries(events, "allocation_plan", phases)
    results = entries(events, "allocation_result", phases)
    successes = phases if hard_mib == 768 else phases[:-1]
    commits = entries(events, "allocation_commit", successes)
    sample_phases = ["before_cuda", "context", "warm_after", "warmed"]
    if hard_mib == OPERATING_MIB:
        sample_phases += ["operating_after", "operating_held"]
    sample_phases += ["contrast_after", "context_only", "after_context"]
    samples = entries(events, "sample", sample_phases)
    base = samples["before_cuda"]
    peak_previous = 0
    peak_source = base["peak_source"]
    demand(peak_source in {"dmem.peak", "sampled_dmem.current"}, "invalid GPU peak source")
    for sample in samples.values():
        charge = number(sample["charge_bytes"])
        peak = number(sample["peak_bytes"])
        total = number(sample["physical_total_bytes"])
        free = number(sample["physical_free_bytes"])
        demand(sample["uuid"] == gpu["uuid"] and sample["bdf"] == gpu["bdf"].lower()
               and sample["driver"] == gpu["driver"]
               and sample["resource"] == f"nvidia/{gpu['bdf'].lower()}/vidmem"
               and sample["cgroup"] == "/sys/fs/cgroup" + worker["cgroup"],
               "device or worker readback mismatch")
        demand(sample["hard_bytes"] == hard and sample["soft_bytes"] == 0
               and charge <= peak <= hard and peak >= peak_previous, "invalid GPU quota/accounting")
        demand(0 < free <= total == base["physical_total_bytes"]
               and abs(total - number(sample["physical_capacity_bytes"])) <= 256 * MIB
               and sample["observer_pid"] == base["observer_pid"] != start["pid"]
               and number(sample["observer_pid"]) > 1
               and sample["observer_cgroup"] == base["observer_cgroup"] == gpu["observer_cgroup"]
               and sample["observer_cgroup"] != worker["cgroup"]
               and not sample["observer_cgroup"].startswith(worker["cgroup"] + "/")
               and number(sample["observer_sample_time"]) >= base["observer_sample_time"],
               "physical headroom observer is inconsistent")
        demand(sample["host_swap_max_bytes"] == 0
               and worker_ram <= number(sample["host_max_bytes"]) <= HOST_CAP - observer_ram
               and number(sample["host_current_bytes"]) <= number(sample["host_peak_bytes"])
               and sample["host_max_bytes"] - sample["host_current_bytes"] >= 512 * MIB
               and sample["host_oom"] == base["host_oom"] == [0, 0],
               "host policy or OOM counters invalidate the trial")
        demand(sample["observed_occupancy_bytes"] == max(charge, base["physical_free_bytes"] - free)
               and sample["observed_occupancy_bytes"] <= ABSOLUTE and free >= reserve,
               "observed physical loss violates absolute occupancy or desktop reserve")
        demand(sample["peak_source"] == peak_source
               and (peak_source == "dmem.peak" or peak == max(peak_previous, charge)),
               "inconsistent sampled or kernel GPU peak")
        peak_previous = peak
    demand(base["charge_bytes"] == base["peak_bytes"] == 0
           and base["physical_free_bytes"] >= (OPERATING_MIB + 8) * MIB + ROUNDING + reserve,
           "invalid idle baseline")
    demand(events.index(base) < events.index(ids[0]) < events.index(samples["context"])
           and events.index(samples["warm_after"]) < events.index(smokes[0])
           < events.index(smokes[1]) < events.index(samples["warmed"]), "invalid smoke event ordering")
    before_phases = {"warm": "context", "operating": "warmed",
                     "contrast": "operating_held" if hard_mib == OPERATING_MIB else "warmed"}
    for phase in phases:
        before = samples[before_phases[phase]]
        after = samples[f"{phase}_after"]
        plan, result = plans[phase], results[phase]
        demand(events.index(before) < events.index(plan) < events.index(result) < events.index(after),
               "events do not surround the allocation")
        request = number(plan["request_bytes"])
        demand(request > 0 and plan["backend"] == backend
               and plan["charge_before_bytes"] == before["charge_bytes"]
               and plan["physical_free_before_bytes"] == before["physical_free_bytes"],
               "allocation plan does not match readback")
        projected = before["charge_bytes"] + request
        demand(before["observed_occupancy_bytes"] + request + ROUNDING <= ABSOLUTE
               and before["physical_free_bytes"] >= request + ROUNDING + reserve,
               "allocation lacked absolute headroom")
        crossing = phase == "contrast" and hard_mib in {512, OPERATING_MIB}
        if crossing:
            demand(hard + MIB <= projected <= hard + 8 * MIB
                   and plan["expected"] == result["result"] == "oom"
                   and result["cuda_code"] == 2
                   and (backend == "pool" or after["charge_bytes"] == before["charge_bytes"])
                   and after["physical_free_bytes"] >= request + ROUNDING + reserve,
                   "allocation-time CUDA OOM with physical headroom is unproven")
        else:
            commit = commits[phase]
            demand(events.index(result) < events.index(commit) < events.index(after)
                   and commit["bytes"] == request
                   and commit["prefix_readback"] == commit["suffix_readback"] == 0x5a,
                   "synchronized allocation read-back is missing")
            delta = after["charge_bytes"] - before["charge_bytes"]
            demand(projected + ROUNDING <= hard and request <= delta <= request + ROUNDING
                   and plan["expected"] == result["result"] == "success" and result["cuda_code"] == 0,
                   "in-budget case lacks successful committed-device allocation")
    if hard_mib == OPERATING_MIB:
        demand(samples["operating_held"]["charge_bytes"] >= 3520 * MIB,
               "operating case lacks meaningful utilization")
    else:
        demand(plans["contrast"]["request_bytes"] >= 128 * MIB, "contrast request too small")
    demand(plans["warm"]["request_bytes"] == 16 * MIB, "warm allocation size mismatch")
    if backend == "pool":
        expected = ["warm_after", "warmed"]
        if hard_mib == OPERATING_MIB:
            expected += ["operating_after"]
        reserved = entries(events, "pool", expected + ["contrast_after", "trimmed"])
        for phase, sample in reserved.items():
            used = number(sample["used_bytes"])
            backing = number(sample["reserved_bytes"])
            demand(used <= backing and (backing == 0 if phase == "trimmed" else used >= 16 * MIB),
                   "pooled allocation backing or trim is unproven")
        if hard_mib in {512, OPERATING_MIB}:
            phase = "warmed" if hard_mib == 512 else "operating_after"
            before, after = reserved[phase], reserved["contrast_after"]
            charge_growth = (samples["contrast_after"]["charge_bytes"]
                             - samples[before_phases["contrast"]]["charge_bytes"])
            backing_growth = after["reserved_bytes"] - before["reserved_bytes"]
            demand(after["used_bytes"] == before["used_bytes"] and charge_growth >= 0
                   and backing_growth >= 0 and abs(charge_growth - backing_growth) <= ROUNDING,
                   "refused pool request changed live bytes or left unexplained device charges")
    else:
        entries(events, "pool", [])
    after = samples["after_context"]
    demand(after["charge_bytes"] == cleanup["initial_bytes"] == cleanup["final_bytes"] == 0
           and gpu["initial_bytes"] == gpu["final_bytes"] == 0
           and after["peak_bytes"] == cleanup["peak_bytes"]
           and cleanup["peak_source"] == peak_source
           and number(gpu["sampled_peak_bytes"]) <= hard
           and (peak_source != "dmem.peak" or gpu["sampled_peak_bytes"] <= after["peak_bytes"])
           and number(worker["memory_peak_bytes"]) >= after["host_peak_bytes"],
           "cleanup or peak accounting is unproven")
    return plans["contrast"]["request_bytes"], {
        "probe_peak_bytes": after["peak_bytes"], "probe_peak_source": peak_source,
        "worker_sampled_peak_bytes": gpu["sampled_peak_bytes"],
    }


def verify(matrix_path):
    """Validate public evidence under the repository's X-00 run archive."""
    root = (REPO_ROOT / matrix_path).resolve(strict=True)
    archive = REPO_ROOT / "experiments/X-00/runs"
    demand(archive in root.parents, "qualification matrix must be in the X-00 run archive")
    return _verify(root, REPO_ROOT, "workstation_qualification")


def _verify(root, path_base, evidence):
    """Validate receipt contents and bind them to an explicitly scoped evidence source."""
    def published(path):
        return path.relative_to(path_base).as_posix()
    inputs = []
    identity = None
    profile_fields = None
    seen_worker = set()
    requests = {}
    for hard_mib in (512, 768, OPERATING_MIB):
        for backend in ("sync", "pool"):
            run = root / f"{hard_mib}-{backend}"
            worker_path = run / "worker.json"
            probe_path = run / "probe.jsonl"
            demand(all(p.resolve() == p for p in (worker_path, probe_path)),
                   "matrix receipts must be ordinary paths beneath the matrix root")
            worker_data, probe_data = worker_path.read_bytes(), probe_path.read_bytes()
            worker = json.loads(worker_data)
            gpu = worker["gpu"]
            demand(worker["mode"] == "qualification" and worker["status"] == "passed"
                   and worker["service_exit"] == 0 and gpu["hard_mib"] == hard_mib
                   and gpu["hard_bytes"] == hard_mib * MIB and gpu["soft_bytes"] == 0,
                   f"worker did not pass the requested trial: {run.name}")
            demand(gpu["probe_sha256"] == sha(probe_data),
                   f"worker does not bind probe output: {run.name}")
            demand(number(gpu["cgroup_inode"]) > 0 and gpu["cgroup_inode"] not in seen_worker,
                   "worker cgroup was not freshly recreated")
            seen_worker.add(gpu["cgroup_inode"])
            group = worker["cgroup"]
            demand(re.fullmatch(
                r"/user\.slice/user-(\d+)\.slice/user@\1\.service/violet\.slice/violet-research\.service",
                group), "unexpected worker cgroup")
            current = {
                field: (gpu[field] if field in gpu or field in GPU_TOOLKIT_FIELDS else worker[field])
                for field in IDENTITY
            }
            demand(current["toolkit_version"] in {"13.5", "13.4.3"}, "unsupported CUDA toolkit")
            for field, value in current.items():
                demand(isinstance(value, str) and value, f"missing evidence identity field {field}")
                if field.endswith("_sha256"):
                    demand(HASH.fullmatch(value), f"invalid {field}")
            if identity is None:
                identity = current
            demand(identity == current, "workstation, code, driver, policy, toolkit or artifact identity changed")
            trial_profile = ({"qualification_profile": worker["qualification_profile"]}
                             if "qualification_profile" in worker else {})
            if profile_fields is None:
                profile_fields = trial_profile
            demand(profile_fields == trial_profile, "X-00 matrix mixes qualification profiles")
            events = [json.loads(line) for line in probe_data.splitlines()]
            request, peaks = probe_checks(events, worker, hard_mib, backend)
            if hard_mib == 512:
                requests[backend] = request
            if hard_mib == 768:
                demand(request == requests[backend], f"{backend} control did not replay the same request")
            inputs.append({
                "hard_mib": hard_mib, "backend": backend,
                "worker": published(worker_path), "worker_sha256": sha(worker_data),
                "probe": published(probe_path), "probe_sha256": sha(probe_data), **peaks,
            })
    status = "qualified" if evidence == "workstation_qualification" else "synthetic_fixture_verified"
    return {"status": status, "schema": 2, "evidence": evidence, "hard_mib": OPERATING_MIB,
            "matrix_path": published(root),
            **identity, **profile_fields, "inputs": inputs}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("matrix", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--check-existing", action="store_true")
    args = parser.parse_args()
    try:
        proof = verify(args.matrix)
        demand(args.output.resolve().parent == REPO_ROOT / proof["matrix_path"],
               "gate JSON must be directly in the matrix directory")
        if args.check_existing:
            demand(json.loads(args.output.read_text()) == proof, "stored proof differs from recomputation")
        else:
            with args.output.open("x") as out:
                json.dump(proof, out, indent=2)
                out.write("\n")
    except (ValueError, OSError, KeyError, TypeError, IndexError) as exc:
        parser.exit(1, f"X-00 unqualified: {exc}\n")


if __name__ == "__main__":
    main()
