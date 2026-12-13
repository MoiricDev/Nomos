"""Mock CPU-only regression fixtures. These contain no GPU trial evidence."""

import copy
import json
from pathlib import Path
import tempfile
import unittest

from qualify import IDENTITY, MIB, _verify, sha, verify

GROUP = "/user.slice/user-1000.slice/user@1000.service/violet.slice/violet-research.service"
BDF = "00000000:01:00.0"
UUID = "GPU-00000000-0000-0000-0000-000000000000"
DRIVER = "test-driver"
WORKER_RAM = 15_932_891_136


def fixture(hard_mib, backend, inode, peak_source="sampled_dmem.current", refused_cache_mib=0, *, idle_mib=7 * 1024):
    cap = hard_mib * MIB
    worker = {field: "a" * 64 for field in IDENTITY}
    worker.update(
        mode="qualification", status="passed", service_exit=0, cgroup=GROUP, memory_peak_bytes=32 * MIB,
        effective={"effective_ram_bytes": WORKER_RAM},
        gpu=dict(
            uuid=UUID, bdf=BDF, driver=DRIVER, hard_mib=hard_mib, hard_bytes=cap, soft_bytes=0,
            toolkit_version="13.5", nvrtc_sha256="b" * 64,
            cgroup_inode=inode, initial_bytes=0, final_bytes=0, observer_cgroup="/uncapped",
            observer_ram_bytes=64 * MIB, sampled_peak_bytes=(124 if peak_source == "sampled_dmem.current" else 116) * MIB,
        ),
    )
    events = []
    peak_mib = 0

    def emit(event, **fields):
        events.append({"event": event, **fields})

    def sample(phase, charge_mib):
        nonlocal peak_mib
        peak_mib = max(peak_mib, charge_mib)
        emit(
            "sample", phase=phase, uuid=UUID, bdf=BDF, driver=DRIVER,
            resource=f"nvidia/{BDF}/vidmem", cgroup="/sys/fs/cgroup" + GROUP,
            hard_bytes=cap, soft_bytes=0, charge_bytes=charge_mib * MIB, peak_bytes=peak_mib * MIB,
            peak_source=peak_source,
            physical_total_bytes=8 * 1024 * MIB, physical_capacity_bytes=8 * 1024 * MIB,
            physical_free_bytes=(idle_mib - charge_mib) * MIB, observed_occupancy_bytes=charge_mib * MIB,
            observer_pid=10, observer_cgroup="/uncapped", observer_sample_time=100,
            host_swap_max_bytes=0, host_max_bytes=WORKER_RAM, host_current_bytes=16 * MIB,
            host_peak_bytes=32 * MIB, host_oom=[0, 0],
        )

    def pool(phase, use_mib, cache_mib=0):
        if backend == "pool":
            emit("pool", phase=phase, reserved_bytes=(use_mib + cache_mib) * MIB,
                 used_bytes=use_mib * MIB)

    def allocate(phase, previous_mib, request_mib, oom=False):
        result = "oom" if oom else "success"
        emit(
            "allocation_plan", phase=phase, backend=backend, request_bytes=request_mib * MIB,
            charge_before_bytes=previous_mib * MIB, physical_free_before_bytes=(idle_mib - previous_mib) * MIB,
            expected=result,
        )
        emit("allocation_result", phase=phase, result=result, cuda_code=2 if oom else 0)
        if not oom:
            emit("allocation_commit", phase=phase, bytes=request_mib * MIB,
                 prefix_readback=0x5A, suffix_readback=0x5A)
        charged = previous_mib + (0 if oom else request_mib)
        cached = refused_cache_mib if oom else 0
        sample(phase + "_after", charged + cached)
        pool(phase + "_after", charged - 100, cached)

    emit("start", schema=1, backend=backend, hard_mib=hard_mib, pid=20 + inode)
    sample("before_cuda", 0)
    emit("cuda_identity", uuid=UUID, bdf=BDF, compute_capability="8.6")
    sample("context", 100)
    allocate("warm", 100, 16)
    emit("kernel_smoke", mode="aot_sm86", readback=0x43)
    emit("kernel_smoke", mode="nvrtc_compute86", readback=0x5C)
    pool("warmed", 16)
    sample("warmed", 116)
    if hard_mib == 3584:
        allocate("operating", 116, 3552 - 116)
        sample("operating_held", 3552)
        allocate("contrast", 3552, 40, oom=True)
    else:
        allocate("contrast", 116, 404, oom=hard_mib == 512)
    pool("trimmed", 0)
    sample("context_only", 100)
    sample("after_context", 0)
    emit("cleanup", initial_bytes=0, final_bytes=0, peak_bytes=peak_mib * MIB, peak_source=peak_source)
    emit("passed")
    return worker, events


class QualificationTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        for index, hard_mib in enumerate((512, 768, 3584), 1):
            for offset, backend in enumerate(("sync", "pool")):
                worker, events = fixture(hard_mib, backend, 2 * index + offset)
                self.write_trial(hard_mib, backend, worker, events)

    def write_trial(self, hard_mib, backend, worker, events):
        run = self.root / f"{hard_mib}-{backend}"
        run.mkdir(exist_ok=True)
        log = "".join(json.dumps(event) + "\n" for event in events).encode()
        (run / "probe.jsonl").write_bytes(log)
        worker["gpu"]["probe_sha256"] = sha(log)
        (run / "worker.json").write_text(json.dumps(worker))

    def check_synthetic(self):
        return _verify(self.root, self.root.parent, "synthetic_fixture")

    def test_schema_and_linkage(self):
        result = self.check_synthetic()
        self.assertEqual(result["status"], "synthetic_fixture_verified")
        self.assertEqual(result["hard_mib"], 3584)
        self.assertEqual(result["evidence"], "synthetic_fixture")
        self.assertGreater(result["inputs"][0]["worker_sampled_peak_bytes"], result["inputs"][0]["probe_peak_bytes"])
        self.assertFalse(Path(result["matrix_path"]).is_absolute())
        with self.assertRaisesRegex(ValueError, "must be in the X-00 run archive"):
            verify(self.root)
        self.assertEqual(len(result["inputs"]), 6)
        log = self.root / "512-sync/probe.jsonl"
        log.write_bytes(log.read_bytes() + b" ")
        with self.assertRaisesRegex(ValueError, "does not bind"):
            self.check_synthetic()

    def test_uncontrolled_oom_cases_cannot_pass_even_if_rehashed(self):
        original_worker, original_events = fixture(512, "sync", 2)
        for kind, phase, field, change in (
            ("allocation_result", "contrast", "cuda_code", 999),
            ("sample", "contrast_after", "charge_bytes", 0),
            ("sample", "contrast_after", "physical_free_bytes", 2048 * MIB),
            ("sample", "contrast_after", "observer_cgroup", GROUP),
            ("sample", "contrast_after", "host_oom", [1, 0]),
            ("sample", "contrast_after", "hard_bytes", 768 * MIB),
            ("sample", "after_context", "charge_bytes", 16 * MIB),
            ("sample", "after_context", "peak_bytes", 117 * MIB),
            ("sample", "after_context", "peak_source", "dmem.peak"),
        ):
            with self.subTest(field=field):
                worker, events = copy.deepcopy((original_worker, original_events))
                event = next(e for e in events if e["event"] == kind and e.get("phase") == phase)
                event[field] = change
                self.write_trial(512, "sync", worker, events)
                with self.assertRaises(ValueError):
                    self.check_synthetic()

    def test_toolkit_version_and_nvrtc_hash_are_bound_to_the_matrix(self):
        result = self.check_synthetic()
        self.assertEqual(result["toolkit_version"], "13.5")
        self.assertEqual(result["nvrtc_sha256"], "b" * 64)
        for field, replacement in (("toolkit_version", "13.4.3"), ("nvrtc_sha256", "c" * 64)):
            with self.subTest(field=field):
                worker, events = fixture(512, "sync", 2)
                worker["gpu"][field] = replacement
                self.write_trial(512, "sync", worker, events)
                with self.assertRaisesRegex(ValueError, "toolkit or artifact identity changed"):
                    self.check_synthetic()
        worker, events = fixture(512, "sync", 2)
        worker["gpu"]["toolkit_version"] = "13.4"
        self.write_trial(512, "sync", worker, events)
        with self.assertRaisesRegex(ValueError, "unsupported CUDA toolkit"):
            self.check_synthetic()
        del worker["gpu"]["toolkit_version"]
        with self.assertRaises(KeyError):
            self.write_trial(512, "sync", worker, events)
            self.check_synthetic()

    def test_fallback_toolkit_passes_with_one_library_for_all_trials(self):
        for index, hard_mib in enumerate((512, 768, 3584), 1):
            for offset, backend in enumerate(("sync", "pool")):
                worker, events = fixture(hard_mib, backend, 2 * index + offset)
                worker["gpu"].update(toolkit_version="13.4.3", nvrtc_sha256="c" * 64)
                self.write_trial(hard_mib, backend, worker, events)
        result = self.check_synthetic()
        self.assertEqual(result["toolkit_version"], "13.4.3")
        self.assertEqual(result["nvrtc_sha256"], "c" * 64)

    def test_worker_and_observer_share_host_ram_budget(self):
        worker, events = fixture(512, "sync", 2)
        worker["effective"]["effective_ram_bytes"] = 16_000_000_000
        self.write_trial(512, "sync", worker, events)
        with self.assertRaisesRegex(ValueError, "aggregate host cap"):
            self.check_synthetic()

    def test_idle_headroom_covers_full_operating_rehearsal(self):
        worker, events = fixture(512, "sync", 2)
        sample = next(e for e in events if e["event"] == "sample" and e["phase"] == "before_cuda")
        sample["physical_free_bytes"] = 5656 * MIB - 1
        self.write_trial(512, "sync", worker, events)
        with self.assertRaisesRegex(ValueError, "invalid idle baseline"):
            self.check_synthetic()

    def test_x50_matrix_accepts_exactly_4800_mib_and_requires_all_trial_profiles(self):
        for index, hard_mib in enumerate((512, 768, 3584), 1):
            for offset, backend in enumerate(("sync", "pool")):
                worker, events = fixture(hard_mib, backend, 2 * index + offset, idle_mib=4800)
                worker["qualification_profile"] = events[0]["qualification_profile"] = "x50-inference"
                self.write_trial(hard_mib, backend, worker, events)
        self.assertEqual(self.check_synthetic()["qualification_profile"], "x50-inference")
        worker, events = fixture(512, "pool", 3, idle_mib=4800)
        self.write_trial(512, "pool", worker, events)
        with self.assertRaisesRegex(ValueError, "mixes qualification profiles"):
            self.check_synthetic()
        worker["qualification_profile"] = events[0]["qualification_profile"] = "x50-inference"
        events[1]["physical_free_bytes"] -= 1
        self.write_trial(512, "pool", worker, events)
        with self.assertRaisesRegex(ValueError, "invalid idle baseline"):
            self.check_synthetic()

    def test_kernel_peak_binds_worker_sampled_peak(self):
        worker, events = fixture(512, "sync", 2, peak_source="dmem.peak")
        self.write_trial(512, "sync", worker, events)
        self.check_synthetic()
        worker["gpu"]["sampled_peak_bytes"] = 124 * MIB
        self.write_trial(512, "sync", worker, events)
        with self.assertRaisesRegex(ValueError, "peak accounting is unproven"):
            self.check_synthetic()

    def test_pool_residency_cannot_pass_even_if_rehashed(self):
        worker, events = fixture(3584, "pool", 7)
        sample = next(e for e in events if e["event"] == "pool" and e["phase"] == "trimmed")
        sample["reserved_bytes"] = MIB
        self.write_trial(3584, "pool", worker, events)
        with self.assertRaisesRegex(ValueError, "trim is unproven"):
            self.check_synthetic()

    def test_refused_pool_request_can_cache_backing_without_adding_live_bytes(self):
        worker, events = fixture(512, "pool", 3, refused_cache_mib=4)
        pool = next(e for e in events if e["event"] == "pool" and e["phase"] == "contrast_after")
        self.write_trial(512, "pool", worker, events)
        self.check_synthetic()
        pool["used_bytes"] += MIB
        self.write_trial(512, "pool", worker, events)
        with self.assertRaisesRegex(ValueError, "changed live bytes"):
            self.check_synthetic()


if __name__ == "__main__":
    unittest.main()
