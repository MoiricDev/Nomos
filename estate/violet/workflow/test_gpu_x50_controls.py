"""Exercise X-50 admission bindings without acquiring the GPU worker."""
from contextlib import ExitStack
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import gpu_worker as gpu
import gpu_x50_controls as controls


class ControlsAdmissionTest(unittest.TestCase):
    def setUp(self):
        stack = self.enterContext(ExitStack())
        self.temp = Path(stack.enter_context(TemporaryDirectory()))
        self.root = self.temp / "x50-runs"
        self.workflow = self.temp / "workflow"
        self.toolkit = self.temp / "toolkit"
        for key, value in {
            "ROOT": self.temp, "HERE": self.workflow, "DEFAULT_TOOLKIT": self.toolkit,
            "X50_TOOLKIT": self.toolkit, "X50_RUN_ROOT": self.root,
            "X50_MODELS": self.temp / "models", "X50_CHECKPOINT": self.temp / "checkpoint",
        }.items():
            stack.enter_context(patch.object(gpu, key, value))
        self.mistral = self.temp / "mistralrs"
        stack.enter_context(patch.object(controls, "C0B_ENGINE", self.mistral))

        model_paths = gpu.x50_model_files()
        for path in model_paths.values():
            self.write(path, path.name)
        self.runner = self.root / "bin/leonardo-flywheel"
        self.write(self.runner, "fake Violet ELF")
        self.runner.chmod(0o700)
        self.libdevice = self.toolkit / "nvvm/libdevice/libdevice.10.bc"
        self.write(self.libdevice, "fixture libdevice")
        self.write(self.toolkit / "lib64/libnvrtc.so", "fixture nvrtc")
        self.verifier = self.root / "bin/metron-agent"
        self.write(self.verifier, "fake verifier")
        self.barb = self.root / "bin/barb-infer"
        self.write(self.barb, "fake BARB ELF")
        self.calibration = self.root / "calibration-input-v1.json"
        self.write(self.calibration, "{}")
        self.candidates = self.root / "candidates-v1.json"
        self.write(self.candidates, {
            "episodes": [
                {"id": "diagnostic", "turns": [{}]},
                {"id": "dev", "turns": [{}, {}], "wrong_episode": {"turns": [{}]}},
            ],
        })
        barb = {
            "binary": self.pin(self.barb),
            "arguments": ["--backend", "cuda", "--accelerator", "blade",
                          "--modernbert-dir", str(model_paths["modernbert_config"].parent),
                          "--qwen-dir", str(model_paths["qwen_config"].parent),
                          "--checkpoint", str(gpu.X50_CHECKPOINT)],
            "weights": self.pin(model_paths["v5_weights"]),
            "tokenizer": self.pin(model_paths["qwen_tokenizer"]),
            "auxiliary_files": [self.pin(path) for key, path in model_paths.items()
                                if key not in {"v5_weights", "qwen_tokenizer"}],
        }
        qwen = gpu.X50_MODELS / "qwen2.5-coder-1.5b-instruct-q4_k_m"
        self.write(self.mistral, "fake Mistral ELF")
        self.write(qwen / "qwen2.5-coder-1.5b-instruct-q4_k_m.gguf", "fake GGUF")
        self.write(qwen / "tokenizer.json", "fake tokenizer")
        self.config = {
            "schema": "violet-x50-run-v1",
            "revisions": {"barb": "a" * 40, "metron": "b" * 40, "violet": "c" * 40},
            "engines": {"c0a": barb, "k1_search": barb, "k32": barb,
                        "c0b": {"binary": self.pin(self.mistral), "arguments": [],
                                "weights": self.pin(qwen / "qwen2.5-coder-1.5b-instruct-q4_k_m.gguf"),
                                "tokenizer": self.pin(qwen / "tokenizer.json"), "auxiliary_files": []}},
            "verifier": self.pin(self.verifier), "calibration": self.pin(self.calibration),
            "candidates": self.pin(self.candidates), "tokens": 128, "tool_calls": 4,
            "seed": 12, "c0b_context_tokens": 4096,
        }
        self.manifest = self.root / "controls-manifest-v1.json"
        self.write(self.manifest, self.config)
        self.registration = gpu.x50_controls_manifest()
        self.profile = {
            "schema": "violet-x50-blade-controls-v1",
            "runner_sha256": gpu.digest(self.runner), "libdevice_sha256": gpu.digest(self.libdevice),
            "manifest_sha256": gpu.digest(self.manifest), "frozen": None,
        }
        self.write(self.registration, self.profile)
        self.calibration_out = self.root / "controls/warm-v1/calibration.json"
        self.calibrate = [str(self.runner), "x50", "calibrate", "--manifest", str(self.manifest),
                          "--out", str(self.calibration_out)]
        self.hardware = dict(uuid="uuid", driver="driver", nvrtc_sha256="nvrtc", toolkit_version="13.5",
                             gate_sha256="e" * 64)
        self.record = dict(command=self.calibrate, toolkit=str(self.toolkit), physical_cores=4,
                           hard_mib=3584, boot_id="new-boot", policy_sha256="policy", runner_sha256="runner",
                           kernel="kernel", cpu_placement={"effective_cpus": [1, 2, 3, 4]},
                           build_receipt=self.registration, gpu=self.hardware.copy())

    @staticmethod
    def write(path, value):
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(value if isinstance(value, str) else json.dumps(value))

    @staticmethod
    def pin(path):
        return {"path": str(path), "sha256": gpu.digest(path)}

    def admit(self, record):
        tracked = self.registration.read_bytes()
        with patch.object(gpu.subprocess, "check_output", return_value=tracked):
            gpu.admit_candidate(record)

    def freeze(self):
        self.admit(self.record)
        self.write(self.calibration_out, {
            "schema": "violet-x50-calibration-v1",
            "manifest_sha256": gpu.digest(self.manifest), "calibration_sha256": gpu.digest(self.calibration),
            "elapsed_us": [9999, *range(1000, 13000, 1000)],
        })
        info = self.record["gpu"]
        controls.verify_output(info)
        self.assertEqual(info["x50_warm_p95_ms"], 12)
        worker_path = self.calibration_out.with_name("worker.json")
        worker = self.record | dict(build_receipt=str(self.registration), status="passed", mode="gpu",
                                    worker_exit=0, boot_id="same-hardware-prior-boot",
                                    gpu=info | dict(x50_candidate_exit=0, final_bytes=0, x50_swap_peak_bytes=0,
                                                    x50_dmem_peak_bytes=1700 * gpu.MIB,
                                                    x50_child_rss_peak_bound_bytes=1800 * gpu.MIB))
        self.write(worker_path, worker)
        frozen = self.root / "controls-frozen-v1.json"
        self.write(frozen, {
            "schema": "violet-x50-freeze-v1", "manifest_sha256": gpu.digest(self.manifest),
            "calibration_sha256": gpu.digest(self.calibration_out), "candidates_sha256": gpu.digest(self.candidates),
            "wall_ms": 12,
        })
        self.profile["frozen"] = {"sha256": gpu.digest(frozen), "calibration_run": "warm-v1",
                                  "worker_sha256": gpu.digest(worker_path)}
        self.write(self.registration, self.profile)
        return frozen, worker_path

    def test_calibration_requires_committed_exact_args_and_pinned_manifest(self):
        self.admit(self.record)
        self.assertEqual(self.record["gpu"]["x50_stage"], "calibrate")
        for command in (
            [*self.calibrate[:-1], str(self.temp / "calibration.json")],
            [*self.calibrate, "--extra"],
            [self.calibrate[0], "x50", "freeze", *self.calibrate[3:]],
        ):
            with self.subTest(command=command), self.assertRaises(ValueError):
                self.admit(self.record | {"command": command})
        with patch.object(gpu.subprocess, "check_output", return_value=b"uncommitted"), self.assertRaisesRegex(
                ValueError, "differs from the committed version"):
            gpu.admit_candidate(self.record)
        self.write(self.manifest, self.config | {"c0b_context_tokens": 2048})
        with self.assertRaisesRegex(ValueError, "artifact differs"):
            self.admit(self.record)

    def test_frozen_run_rejects_wrong_sha_worker_drift_and_budget_drift(self):
        frozen, worker = self.freeze()
        output = self.root / "controls/scored-v1/predictions.json"
        command = [str(self.runner), "x50", "run", "--manifest", str(self.manifest),
                   "--frozen", str(frozen), "--expected-sha", gpu.digest(frozen),
                   "--arm", "wrong-episode", "--out", str(output)]
        request = self.record | dict(command=command, gpu=self.hardware.copy())
        self.admit(request)
        self.assertEqual(request["gpu"]["x50_arm"], "wrong_episode")
        self.assertEqual(request["gpu"]["x50_wall_ms"], 12)
        self.assertEqual(request["gpu"]["x50_prediction_keys_sha256"], controls.row_keys_pin([("dev", 0), ("dev", 1)]))
        with self.assertRaisesRegex(ValueError, "exact committed frozen"):
            self.admit(request | {"command": [*command[:8], "0" * 64, *command[9:]]})
        self.write(worker, json.loads(worker.read_text()) | {"status": "failed"})
        with self.assertRaisesRegex(ValueError, "artifact differs"):
            self.admit(request)
        self.profile["frozen"]["worker_sha256"] = gpu.digest(worker)
        self.write(self.registration, self.profile)
        with self.assertRaisesRegex(ValueError, "matching successful calibration worker"):
            self.admit(request)
        self.write(worker, json.loads(worker.read_text()) | {"status": "passed"})
        self.write(frozen, json.loads(frozen.read_text()) | {"wall_ms": 11})
        self.profile["frozen"].update(sha256=gpu.digest(frozen), worker_sha256=gpu.digest(worker))
        self.write(self.registration, self.profile)
        with self.assertRaisesRegex(ValueError, "measured calibration p95"):
            self.admit(request)

    def test_terminal_output_keeps_timeouts_but_rejects_missing_candidate_rows(self):
        frozen, _ = self.freeze()
        output = self.root / "controls/scored-v1/predictions.json"
        command = [str(self.runner), "x50", "run", "--manifest", str(self.manifest),
                   "--frozen", str(frozen), "--expected-sha", gpu.digest(frozen),
                   "--arm", "wrong-episode", "--out", str(output)]
        request = self.record | dict(command=command, gpu=self.hardware.copy())
        self.admit(request)
        result = {
            "schema": "violet-x50-predictions-v1", "arm": "wrong_episode", "frozen_sha256": gpu.digest(frozen),
            "manifest_sha256": gpu.digest(self.manifest), "candidates_sha256": gpu.digest(self.candidates),
            "rows": [{"episode": "dev", "turn": 0, "error": None, "response": {}},
                     {"episode": "dev", "turn": 1, "error": "timeout", "response": None}],
        }
        self.write(output, result)
        controls.verify_output(request["gpu"])
        self.assertEqual(request["gpu"]["x50_prediction_failures"], 1)
        self.write(output, result | {"rows": result["rows"][:1]})
        with self.assertRaisesRegex(ValueError, "omits, duplicates, or reorders"):
            controls.verify_output(request["gpu"])

    def test_translator_reuses_frozen_envelope_and_checks_checkpoint_provenance(self):
        frozen, _ = self.freeze()
        runner = self.root / "bin/leonardo-flywheel-launch"
        renderer = self.root / "bin/barb-infer-launch"
        for path in (runner, renderer):
            self.write(path, "fixture ELF")
            path.chmod(0o700)
        local_phase0 = self.root / "verification/phase0-qualified.json"
        self.write(local_phase0, {"schema": "violet-x50-phase0-local-v1", "status": "qualified",
                            "cu_spent": 0, "controls": {"frozen_sha256": gpu.digest(frozen)}})
        phase0 = self.root / "verification/phase0-launch.json"
        gates = {}
        for name in ("controls_scoring", "session_memory", "trajectory_custody", "verification_rendering"):
            gate = self.root / "verification" / f"{name}.json"
            self.write(gate, {"schema": "violet-x50-phase0-gate-v1", "gate": name, "passed": True,
                              "evidence": [self.pin(frozen)]})
            gates[name] = self.pin(gate)
        self.write(phase0, {"schema": "violet-x50-phase0-launch-v1", "gates": gates,
                            "qualified_phase0": self.pin(local_phase0), "train_shard_sha256": "a" * 64,
                            "custody_receipt_sha256": "b" * 64, "probe_sha256": "c" * 64})
        stage = self.root / "translators/pilot-t1"
        adapter = stage / "adapters.safetensors"
        checkpoint = stage / "manifest.json"
        self.write(adapter, "trained T1 fixture")
        model_paths = gpu.x50_model_files()
        checkpoint_data = {
            "schema": "barb.x50.adapter-checkpoint.v1", "arm": "t1", "global_step": 12,
            "adapters_sha256": gpu.digest(adapter), "brain_sha256": gpu.digest(model_paths["v5_weights"]),
            "donor_sha256": gpu.digest(model_paths["qwen_weights"]),
            "donor_tokenizer_sha256": gpu.digest(model_paths["qwen_tokenizer"]),
        }
        self.write(checkpoint, checkpoint_data)
        registration = stage / "registration.json"
        translator = {
            "schema": "violet-x50-translator-v1", "arm": "t1", "stage": "pilot",
            "revisions": self.config["revisions"], "rubric_sha256": "a" * 64,
            "phase0_receipt": self.pin(phase0), "base_manifest": self.pin(self.manifest),
            "frozen": self.pin(frozen), "binary": self.pin(renderer), "adapter": self.pin(adapter),
            "checkpoint_manifest": self.pin(checkpoint),
            "donor": {name: self.pin(model_paths[f"qwen_{name}"]) for name in ("weights", "tokenizer", "config", "generation_config")},
        }

        def configure():
            self.write(registration, translator)
            pin = gpu.digest(registration)
            self.write(self.registration, {
                "schema": "violet-x50-blade-translator-v1", "runner_sha256": gpu.digest(runner),
                "libdevice_sha256": gpu.digest(self.libdevice), "base_manifest_sha256": gpu.digest(self.manifest),
                "registration_sha256": pin, "frozen": self.profile["frozen"],
            })
            output = stage / "runs/wrong-dev/predictions.json"
            command = [str(runner), "x50", "translator-run", "--registration", str(registration),
                       "--registration-sha", pin, "--arm", "t1-wrong-episode", "--out", str(output)]
            return self.record | dict(command=command, gpu=self.hardware.copy())

        request = configure()
        self.admit(request)
        self.assertEqual(request["gpu"]["x50_checkpoint_sha256"], gpu.digest(checkpoint))
        self.assertEqual(request["gpu"]["x50_frozen_sha256"], gpu.digest(frozen))
        self.assertEqual(request["gpu"]["x50_prediction_keys_sha256"], controls.row_keys_pin([("dev", 0), ("dev", 1)]))
        with self.assertRaisesRegex(ValueError, "invalid X-50 translator registration"):
            self.admit(request | {"command": [*request["command"][:8], "t2", *request["command"][9:]]})
        self.write(checkpoint, checkpoint_data | {"brain_sha256": "f" * 64})
        translator["checkpoint_manifest"] = self.pin(checkpoint)
        with self.assertRaisesRegex(ValueError, "does not bind"):
            self.admit(configure())


if __name__ == "__main__":
    unittest.main()
