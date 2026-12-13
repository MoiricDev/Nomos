from hashlib import sha256
from importlib.util import module_from_spec, spec_from_file_location
import io
import json
import os
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import gpu_worker as gpu


class AdmissionTest(unittest.TestCase):
    def test_x50_pins_qualified_executables_toolkit_models_and_exact_argv(self):
        with TemporaryDirectory() as directory:
            root = Path(directory)
            run_root = root / "x50-runs"
            manifest = root / "workflow/x50-gpu.json"
            toolkit = root / "cuda"
            with (patch.object(gpu, "ROOT", root), patch.object(gpu, "HERE", manifest.parent),
                  patch.object(gpu, "X50_RUN_ROOT", run_root), patch.object(gpu, "X50_TOOLKIT", toolkit),
                  patch.object(gpu, "DEFAULT_TOOLKIT", toolkit),
                  patch.object(gpu, "X50_MODELS", root / "models"),
                  patch.object(gpu, "X50_CHECKPOINT", root / "checkpoint")):
                binary = run_root / "bin/barb-infer"
                verifier = run_root / "bin/metron-agent"
                libdevice = toolkit / "nvvm/libdevice/libdevice.10.bc"
                artifacts = {"barb_infer": binary, "metron_agent": verifier, "libdevice": libdevice}
                models = gpu.x50_model_files()
                for name, path in (artifacts | models).items():
                    path.parent.mkdir(parents=True, exist_ok=True)
                    path.write_text(name)
                    path.chmod(0o700)
                nvrtc = toolkit / "lib64/libnvrtc.so"
                nvrtc.parent.mkdir()
                nvrtc.write_text("nvrtc")
                fixture = run_root / "inputs/qualification.json"
                fixture.parent.mkdir()
                fixture.write_text(json.dumps({"scenarios": [{"turns": ["prompt"] * 64}]}))
                profile = {
                    "schema": "violet-x50-blade-rehearsal-v1",
                    "revisions": {"barb": "a" * 40, "metron": "b" * 40},
                    "artifacts": {name: gpu.digest(path) for name, path in artifacts.items()},
                    "models": {name: gpu.digest(path) for name, path in models.items()},
                    "fixtures": {"qualification": gpu.digest(fixture)},
                }
                manifest.parent.mkdir()
                manifest.write_text(json.dumps(profile))
                output = run_root / "rehearsals/run-a/reply.json"
                argv = list(map(str, [
                    binary, "--backend", "cuda", "--accelerator", "blade", "--eval-conversations", fixture,
                    "--modernbert-dir", gpu.X50_MODELS / "modernbert-base",
                    "--qwen-dir", gpu.X50_MODELS / "qwen2.5-coder-1.5b-instruct",
                    "--checkpoint", gpu.X50_CHECKPOINT, "--metron-verifier", verifier,
                    "--deliberation-steps", "32", "--freeform-max-tokens", "16", "--out", output,
                ]))
                record = dict(build_receipt=manifest, command=argv, toolkit=toolkit, hard_mib=3584,
                              physical_cores=4, gpu={})
                tracked = manifest.read_bytes()
                with patch.object(gpu.subprocess, "check_output", return_value=tracked):
                    gpu.admit_candidate(record)
                    self.assertEqual(record["gpu"]["x50_turns"], 64)
                    self.assertEqual(record["gpu"]["x50_registration_sha256"], sha256(tracked).hexdigest())
                    for change in (
                        {"command": [*argv[:-1], str(root / "other.json")]},
                        {"command": [*argv, "--allow-local-holdout"]},
                        {"physical_cores": 3},
                        {"hard_mib": 3072},
                        {"toolkit": root},
                    ):
                        with self.subTest(change=change), self.assertRaises(ValueError):
                            gpu.admit_candidate(record | change)
                    output.parent.mkdir(parents=True)
                    output.write_text("{}")
                    with self.assertRaisesRegex(ValueError, "fresh registered"):
                        gpu.admit_candidate(record)
                    output.unlink()
                    verifier.write_text("drift")
                    with self.assertRaisesRegex(ValueError, "metron_agent"):
                        gpu.admit_candidate(record)
                    verifier.write_text("metron_agent")
                    fixture.write_text(json.dumps({"scenarios": [{"turns": ["prompt"] * 63}]}))
                    with self.assertRaisesRegex(ValueError, "public_fixture"):
                        gpu.admit_candidate(record)
                    manifest.write_text(json.dumps(profile | {"fixtures": {"qualification": gpu.digest(fixture)}}))
                    with self.assertRaisesRegex(ValueError, "differs from the committed version"):
                        gpu.admit_candidate(record)
                with patch.object(gpu.subprocess, "check_output", return_value=manifest.read_bytes()):
                    with self.assertRaisesRegex(ValueError, "turn envelope"):
                        gpu.admit_candidate(record)

    def test_x50_resource_gate_uses_exact_post_exit_kernel_peak_and_rss(self):
        with TemporaryDirectory() as directory:
            leaf = Path(directory)
            counter = leaf / "dmem.peak"
            swap = leaf / "memory.swap.peak"
            measurements = {"sampled_peak_bytes": 1200 * gpu.MIB}
            counter.write_text(f"{gpu.KEY} {1430 * gpu.MIB}\n")
            swap.write_text("0\n")
            with patch.object(gpu.resource, "getrusage", return_value=SimpleNamespace(ru_maxrss=2000 * 1024)):
                gpu.finish_x50(measurements, leaf)
                self.assertEqual(measurements["x50_dmem_peak_bytes"], 1430 * gpu.MIB)
                self.assertEqual(measurements["x50_child_rss_peak_bound_bytes"], 2000 * gpu.MIB)
                counter.write_text(f"{gpu.KEY} {3073 * gpu.MIB}\n")
                with self.assertRaisesRegex(ValueError, "VRAM peak"):
                    gpu.finish_x50(measurements, leaf)
                counter.write_text(f"{gpu.KEY} {1430 * gpu.MIB}\n")
                swap.write_text("4096\n")
                with self.assertRaisesRegex(ValueError, "non-zero cgroup swap"):
                    gpu.finish_x50(measurements, leaf)
                counter.unlink()
                with self.assertRaises(FileNotFoundError):
                    gpu.finish_x50(measurements, leaf)

    def test_x50_output_is_hash_bound_and_a_partial_session_fails(self):
        with TemporaryDirectory() as directory:
            path = Path(directory) / "reply.json"
            measurements = {"x50_output": str(path), "x50_turns": 64, "x50_scenarios": 1}
            summary = {"scenario_count": 1, "total_turns": 64, "error_turns": 0, "max_kv_growth_bytes": 0}
            path.write_text(json.dumps(summary))
            gpu.verify_x50_output(measurements)
            self.assertEqual(measurements["x50_output_sha256"], gpu.digest(path))
            for change in ({"total_turns": 63}, {"error_turns": 1}, {"max_kv_growth_bytes": 1}):
                path.write_text(json.dumps(summary | change))
                with self.subTest(change=change), self.assertRaisesRegex(ValueError, "did not complete"):
                    gpu.verify_x50_output(measurements)

    def test_x50_qualification_requires_allocator_and_authorized_titans_evidence(self):
        measurements = {"x50_turns": 64}
        reading = {"bytes_in_use": 1024, "bytes_reserved": 2048, "allocations": 2}
        turns = [{
            "error": None, "recurrence_steps": 32, "kv_growth_bytes": 0,
            "user_prompt": "/remember budget=64 MiB" if index == 1 else "Recall the budget.",
            "trace": {
                "session_id": "session", "turn_revision": index, "route": "direct",
                "kv_ring_bytes": 1024, "titans_bytes": 4096, "titans_revision": 1,
                "allocator_before": reading, "allocator_after_recurrence": reading,
                "allocator_after_turn": reading,
            },
        } for index in range(1, 65)]
        result = {"scenarios": [{"turns": turns}]}
        gpu.verify_x50_qualification_traces(measurements, result)
        self.assertEqual(measurements["x50_titans_final_revision"], 1)
        self.assertEqual(measurements["x50_sampled_pool_reserved_peak_bytes"], 2048)
        for field, value, message in (
            ("allocator_after_turn", None, "CUDA allocator"),
            ("titans_revision", 2, "KV or Titans"),
            ("kv_ring_bytes", 2048, "fixed KV"),
        ):
            old = turns[-1]["trace"][field]
            turns[-1]["trace"][field] = value
            with self.subTest(field=field), self.assertRaisesRegex(ValueError, message):
                gpu.verify_x50_qualification_traces(measurements, result)
            turns[-1]["trace"][field] = old

    def test_limit_requires_both_numeric_getter_fields(self):
        reply = "namespace: /sys/fs/cgroup/path\n soft limit: 0 MiB\n hard limit: 512 MiB"
        gpu.numeric_limits(reply, 512)
        for invalid in ("Unable to get memory limit: Not Supported", reply.replace("0 MiB", "1 MiB"),
                        reply.replace("512 MiB", "max"), reply.replace("512 MiB", "3584 MiB")):
            with self.subTest(invalid=invalid), self.assertRaises(ValueError):
                gpu.numeric_limits(invalid, 512)

    def test_missing_device_charge_never_counts_as_zero(self):
        with TemporaryDirectory() as directory:
            root = Path(directory)
            node = root / "dmem.current"
            node.write_text("nvidia/other/vidmem 0\n")
            with self.assertRaises(ValueError):
                gpu.charge(root)
            node.write_text(gpu.KEY + " 0\n")
            self.assertEqual(gpu.charge(root), 0)
            node.unlink()
            with self.assertRaises(FileNotFoundError):
                gpu.charge(root)

    def test_missing_gate_rejected_before_privileged_setter(self):
        with TemporaryDirectory() as directory:
            root = Path(directory)
            for name in ("bin/nvcc", "lib64/libnvrtc.so"):
                target = root / name
                target.parent.mkdir()
                target.touch()
            (root / "version.json").write_text('{"cuda":{"version":"13.5.0"}}')
            record = {"mode": "gpu", "toolkit": str(root), "hard_mib": 3584, "gate": None,
                      "build_receipt": str(gpu.x50_manifest())}
            with patch("gpu_worker.identify", return_value={"uuid": "test"}), patch("gpu_worker.configure") as setter:
                with self.assertRaisesRegex(ValueError, "verified X-00 gate"):
                    gpu.execute(record, root, root / "worker.json", root / "cancel", None)
                setter.assert_not_called()

    def test_even_recomputed_proof_is_tied_to_live_boot_and_toolkit(self):
        fields = ("uuid", "bdf", "driver", "hard_mib", "helper_sha256", "observer_sha256",
                  "probe_binary_sha256", "cubin_sha256", "toolkit_version", "nvrtc_sha256")
        record = dict.fromkeys(("boot_id", "kernel", "cgroup", "policy_sha256", "runner_sha256"), "live")
        info = dict.fromkeys(fields, "test")
        proof = dict(record, **info, status="qualified")
        record["gpu"] = info
        with TemporaryDirectory() as directory, patch("gpu_worker.command") as recheck:
            target = Path(directory) / "gate.json"
            for key in ("boot_id", "driver", "runner_sha256", "nvrtc_sha256", "helper_sha256", "status"):
                target.write_text(json.dumps({**proof, key: "different"}))
                with self.subTest(key=key), self.assertRaises(ValueError):
                    gpu.verify_gate(record, str(target))
            target.write_text("[]")
            with self.assertRaises(ValueError):
                gpu.verify_gate(record, str(target))
            target.write_text(json.dumps(proof))
            gpu.verify_gate(record, str(target))
            self.assertEqual(recheck.call_args.args[0][-1], "--check-existing")

    def test_model_candidate_binds_committed_campaign_config(self):
        with TemporaryDirectory() as directory:
            root = Path(directory)
            campaign = root / "experiments/model-comparisons/runs/pilot"
            build = campaign / "build"
            build.mkdir(parents=True)
            config = campaign / "configs/frozen.json"
            config.parent.mkdir()
            config.write_text('{"seed":1}\n')
            binary = root / "violet-model-study"
            binary.write_bytes(b"candidate")
            toolkit = root / "cuda"
            component = toolkit / "lib64/libnvrtc.so"
            component.parent.mkdir(parents=True)
            component.write_bytes(b"runtime")
            manifest = build / "binary.sha256"
            manifest.write_text(f"{gpu.digest(binary)}  {binary.name}\n")
            components = build / "toolkit-components.sha256"
            components.write_text(f"{gpu.digest(component)}  lib64/libnvrtc.so\n")
            tracked = {f"HEAD:{p.relative_to(root)}": p.read_bytes() for p in (manifest, components, config)}
            record = dict(build_receipt=manifest, command=[binary, config], toolkit=toolkit,
                          gpu={"toolkit_version": "13.5"})
            with patch.object(gpu, "ROOT", root), patch.object(
                    gpu.subprocess, "check_output", side_effect=lambda argv, **_: tracked[argv[-1]]):
                gpu.admit_candidate(record)
                self.assertEqual(record["gpu"]["config_sha256"], gpu.digest(config))
                record["command"] = [binary, config, "--extra"]
                with self.assertRaisesRegex(ValueError, "matching invocation"):
                    gpu.admit_candidate(record)
                record["command"] = [binary, config]
                config.write_text('{"seed":2}\n')
                with self.assertRaisesRegex(ValueError, "differs from the committed version"):
                    gpu.admit_candidate(record)

    def test_vision_pilot_only_accepts_the_committed_fixed_operation(self):
        with TemporaryDirectory() as directory, patch.object(gpu, "ROOT", Path(directory)):
            manifest = gpu.vision_manifest("pilot")
            script = manifest.with_name("pilot.py")
            manifest.parent.mkdir(parents=True)
            manifest.touch()
            command = [str(Path(sys.executable).resolve()), "-I", "-B", str(script), "cuda"]
            record = dict(build_receipt=manifest, command=command, physical_cores=4, gpu={})
            with patch.object(gpu, "reviewed_bytes", return_value=b"committed") as reviewed:
                gpu.admit_candidate(record)
                self.assertEqual(record["gpu"]["profile"], "x31-smolvlm-development")
                self.assertIn("experiments/X-31/gpu/vision.py", record["gpu"]["source_sha256"])
                self.assertIn(manifest, [call.args[0] for call in reviewed.call_args_list])
                for change in (dict(command=[*command, "--extra"]), dict(physical_cores=3)):
                    with self.subTest(change=change), self.assertRaisesRegex(ValueError, "exact reviewed invocation"):
                        gpu.admit_candidate(record | change)

            film_manifest = gpu.vision_manifest("film")
            film_manifest.touch()
            film_command = [*command[:3], str(film_manifest.with_name("film.py")), "mit"]
            film = record | dict(build_receipt=film_manifest, command=film_command, gpu={})
            with patch.object(gpu, "reviewed_bytes", return_value=b"committed"):
                gpu.admit_candidate(film)
                self.assertEqual(film["gpu"]["profile"], "x31-smolvlm-film")
                self.assertEqual(film["gpu"]["film_slot"], "mit")
                with self.assertRaisesRegex(ValueError, "exact reviewed invocation"):
                    gpu.admit_candidate(film | dict(command=[*film_command[:-1], "held"]))

                temporal_command = [*film_command[:-1], "nextgqa-temporal"]
                temporal = film | dict(command=temporal_command, gpu={})
                gpu.admit_candidate(temporal)
                self.assertEqual(temporal["gpu"]["profile"], "x31-smolvlm-film")
                self.assertEqual(temporal["gpu"]["film_slot"], "nextgqa-temporal")
                self.assertEqual(temporal["gpu"]["experiment"], "x30-nextgqa-temporal-v1")
                self.assertEqual(temporal["gpu"]["vision_output"],
                                 "/data/violet/x30-nextgqa-intake/temporal-v1/gpu")
                for change in (dict(physical_cores=3), dict(command=[*temporal_command, "/tmp/input"]),
                               dict(build_receipt=manifest, command=[*command[:-1], "nextgqa-temporal"])):
                    with self.subTest(change=change), self.assertRaisesRegex(ValueError, "exact reviewed invocation"):
                        gpu.admit_candidate(temporal | change)

    def test_directed_requires_the_committed_registration_and_fixed_invocation(self):
        with TemporaryDirectory() as directory, patch.object(gpu, "ROOT", Path(directory)):
            manifest = gpu.vision_manifest("film")
            manifest.parent.mkdir(parents=True)
            manifest.touch()
            registration_path = gpu.vision_manifest(gpu.DIRECTED_SLOT)
            registration = dict(schema="violet-nextgqa-directed-gpu-registration-v1",
                                projection_sha256="c" * 64, request_count=56)
            registration_path.write_text(json.dumps(registration))
            command = [str(Path(sys.executable).resolve()), "-I", "-B",
                       str(manifest.with_name("film.py")), gpu.DIRECTED_SLOT]
            record = dict(build_receipt=manifest, command=command, physical_cores=4, gpu={})
            tracked = {f"HEAD:{registration_path.relative_to(directory)}": registration_path.read_bytes()}

            def reviewed(argv, **kwargs):
                return tracked.get(argv[-1], b"committed")

            real_review = gpu.reviewed_bytes
            with (patch.object(gpu.subprocess, "check_output", side_effect=reviewed),
                  patch.object(gpu, "reviewed_bytes", side_effect=lambda path:
                               real_review(path) if path == registration_path else b"committed")):
                gpu.admit_candidate(record)
                self.assertEqual(record["gpu"]["profile"], "x31-smolvlm-film")
                self.assertEqual(record["gpu"]["film_slot"], gpu.DIRECTED_SLOT)
                self.assertEqual(record["gpu"]["vision_output"],
                                 "/data/violet/x30-nextgqa-intake/directed-v1/gpu")
                self.assertEqual(record["gpu"]["vision_projection_sha256"], registration["projection_sha256"])
                checksum = gpu.digest(registration_path)
                self.assertEqual(record["gpu"]["vision_registration_sha256"], checksum)
                self.assertEqual(record["gpu"]["source_sha256"][str(registration_path.relative_to(directory))],
                                 checksum)
                for change in (dict(command=[*command, "/tmp/input"]), dict(physical_cores=3)):
                    with self.subTest(change=change), self.assertRaisesRegex(ValueError, "exact reviewed invocation"):
                        gpu.admit_candidate(record | change)
                registration_path.write_text(json.dumps(registration | {"request_count": 55}))
                with self.assertRaisesRegex(ValueError, "differs from the committed version"):
                    gpu.admit_candidate(record)
                tracked[f"HEAD:{registration_path.relative_to(directory)}"] = registration_path.read_bytes()
                with self.assertRaisesRegex(ValueError, "invalid directed vision registration"):
                    gpu.admit_candidate(record)


    def test_motion_video_pins_both_invocations_and_substitute_dependencies(self):
        with TemporaryDirectory() as directory, patch.object(gpu, "ROOT", Path(directory)):
            manifest = gpu.motion_manifest()
            manifest.parent.mkdir(parents=True)
            manifest.touch()
            registration = {
                "schema": "violet-x30-motion-gpu-registration-v1",
                "release_sha256": "a" * 64,
                "dependencies_sha256": "b" * 64,
                "projections": {"probe": "c" * 64, "main": "d" * 64},
            }
            with (patch.object(gpu, "reviewed_bytes", return_value=json.dumps(registration).encode()),
                  patch.object(gpu, "digest", return_value="b" * 64) as digest):
                for slot, projection in registration["projections"].items():
                    base = gpu.MOTION_ROOT / slot
                    command = [str(Path(sys.executable).resolve()), "-I", "-B",
                               str(manifest.with_name("invoke.py")), str(base / "input"), projection,
                               str(gpu.MOTION_ROOT / "checkpoint.release.json"), "a" * 64,
                               str(base / "gpu-v1")]
                    record = dict(build_receipt=manifest, command=command, physical_cores=4, gpu={})
                    gpu.admit_candidate(record)
                    self.assertEqual(record["gpu"]["motion_slot"], slot)
                    self.assertEqual(record["gpu"]["vision_projection_sha256"], projection)
                    for change in (dict(command=[*command[:-1], "/tmp/output"]), dict(physical_cores=3)):
                        with self.assertRaisesRegex(ValueError, "exact reviewed invocation"):
                            gpu.admit_candidate(record | change)
                digest.return_value = "e" * 64
                with self.assertRaisesRegex(ValueError, "supplementary libraries differ"):
                    gpu.admit_candidate(record)

    def test_object_motion_admission_binds_release_input_and_output(self):
        with TemporaryDirectory() as temp, patch.object(gpu, "ROOT", Path(temp)):
            manifest = gpu.object_motion_manifest()
            manifest.parent.mkdir(parents=True)
            manifest.touch()
            release = gpu.OBJECT_MOTION_ROOT / "checkpoint.release.json"
            folder = gpu.OBJECT_MOTION_ROOT / "main"
            binding = folder / "input/binding.json"
            profile = {"schema": "violet-x30-sam2-gpu-registration-v1", "checkpoint_sha256": "a" * 64,
                       "slots": {"probe": "b" * 64, "main": "c" * 64}}
            python = Path(sys.executable).resolve()
            command = [str(python), "-I", "-B", str(manifest.with_name("invoke.py")),
                       str(binding.parent), "c" * 64, str(release), "a" * 64, str(folder / "gpu-v1")]
            record = dict(build_receipt=manifest, command=command, physical_cores=4, gpu={})
            hashes = {release: "a" * 64, binding: "c" * 64, python: "d" * 64}
            with (patch.object(gpu, "reviewed_bytes", return_value=json.dumps(profile).encode()),
                  patch.object(gpu, "digest", side_effect=hashes.__getitem__)):
                gpu.admit_candidate(record)
                self.assertEqual(record["gpu"]["motion_slot"], "main")
                self.assertEqual(record["gpu"]["vision_projection_sha256"], "c" * 64)
                with self.assertRaisesRegex(ValueError, "exact reviewed invocation"):
                    gpu.admit_candidate(record | {"command": [*command[:-1], "/tmp/wrong-output"]})
                hashes[binding] = "e" * 64
                with self.assertRaisesRegex(ValueError, "projection binding differs"):
                    gpu.admit_candidate(record)
                hashes[release] = "e" * 64
                with self.assertRaisesRegex(ValueError, "checkpoint release differs"):
                    gpu.admit_candidate(record)

    def test_referring_expression_pins_count_input_release_and_output(self):
        with TemporaryDirectory() as temp:
            root = Path(temp)
            data = root / "data"
            with patch.multiple(gpu, ROOT=root, REFERRING_ROOT=data, NAMED_MOTION_ROOT=root / "previous"):
                manifest = gpu.referring_manifest()
                manifest.parent.mkdir(parents=True)
                manifest.touch()
                projection = data / "input"
                projection.mkdir(parents=True)
                inputs = projection / "manifest.json"
                raw = json.dumps({"schema": "violet-referring-expression-input-v1", "cases": [{}] * 24}).encode()
                inputs.write_bytes(raw)
                binding = sha256(raw).hexdigest()
                release = gpu.NAMED_MOTION_ROOT / "checkpoint.release.json"
                python = Path(sys.executable).resolve()
                command = [str(python), "-I", "-B", str(manifest.with_name("invoke.py")),
                           str(projection), binding, str(release), "a" * 64, str(data / "gpu-v1")]
                record = dict(build_receipt=manifest, command=command, physical_cores=4, gpu={})
                profile = {"schema": "violet-x30-referring-gpu-v1", "detector_release_sha256": "a" * 64,
                           "manifest_sha256": binding, "image_count": 24}
                hashes = {python: "b" * 64, release: "a" * 64}
                with (patch.object(gpu, "reviewed_bytes", side_effect=lambda _: json.dumps(profile).encode()),
                      patch.object(gpu, "digest", side_effect=hashes.__getitem__)):
                    gpu.admit_candidate(record)
                    self.assertEqual(record["gpu"]["referring_image_count"], 24)
                    self.assertEqual(record["gpu"]["vision_projection_sha256"], binding)
                    with self.assertRaisesRegex(ValueError, "exact reviewed invocation"):
                        gpu.admit_candidate(record | {"command": [*command[:-1], "/tmp/unregistered"]})
                    profile["image_count"] = 22
                    with self.assertRaisesRegex(ValueError, "count differs"):
                        gpu.admit_candidate(record)
                    profile["image_count"] = 24
                    inputs.write_bytes(raw + b" ")
                    with self.assertRaisesRegex(ValueError, "inputs differ"):
                        gpu.admit_candidate(record)

    def test_ranking_uses_distinct_proposal_and_clip_lanes(self):
        with TemporaryDirectory() as temp:
            root = Path(temp)
            data, previous = root / "ranking-data", root / "detector"
            with patch.multiple(gpu, ROOT=root, RANKING_ROOT=data, NAMED_MOTION_ROOT=previous):
                python = Path(sys.executable).resolve()
                detector = gpu.referring_manifest().with_name("invoke.py")
                clip = gpu.ranking_manifest("rank").with_name("invoke.py")
                releases = {"proposals": previous / "checkpoint.release.json", "rank": data / "release.json"}
                hashes = {python: "c" * 64, releases["proposals"]: "a" * 64, releases["rank"]: "b" * 64}
                for stage, slot, launch in (("proposals", "detector", detector), ("rank", "rank", clip)):
                    with self.subTest(stage=stage):
                        manifest = gpu.ranking_manifest(stage)
                        manifest.parent.mkdir(parents=True, exist_ok=True)
                        manifest.touch()
                        projection = data / f"{slot}-input"
                        projection.mkdir(parents=True)
                        path = projection / "manifest.json"
                        suffix = "rank-input-v1" if stage == "rank" else "expression-input-v1"
                        content = json.dumps({"schema": f"violet-referring-{suffix}", "cases": [{}] * 24}).encode()
                        path.write_bytes(content)
                        binding = sha256(content).hexdigest()
                        release = releases[stage]
                        marker = "-rank" if stage == "rank" else ""
                        model = "clip" if stage == "rank" else "detector"
                        profile = {"schema": f"violet-x30-referring{marker}-gpu-v1", "image_count": 24,
                                   f"{model}_release_sha256": hashes[release], "manifest_sha256": binding}
                        command = [str(python), "-I", "-B", str(launch), str(projection),
                                   binding, str(release), hashes[release], str(data / f"{slot}-gpu")]
                        record = dict(build_receipt=manifest, command=command, physical_cores=4, gpu={})
                        with (patch.object(gpu, "reviewed_bytes", return_value=json.dumps(profile).encode()),
                              patch.object(gpu, "digest", side_effect=hashes.__getitem__)):
                            gpu.admit_candidate(record)
                            self.assertEqual(record["gpu"]["vision_output"], str(data / f"{slot}-gpu"))
                            with self.assertRaisesRegex(ValueError, "exact reviewed invocation"):
                                gpu.admit_candidate(record | {"command": [*command[:3], str(root / "wrong.py"), *command[4:]]})

    def test_named_object_motion_binds_each_stage_to_its_model(self):
        with TemporaryDirectory() as temp, patch.object(gpu, "ROOT", Path(temp)):
            manifest = gpu.named_motion_manifest()
            manifest.parent.mkdir(parents=True)
            manifest.touch()
            python = Path(sys.executable).resolve()
            det_release = gpu.NAMED_MOTION_ROOT / "checkpoint.release.json"
            sam_release = gpu.OBJECT_MOTION_ROOT / "checkpoint.release.json"
            profile = {"schema": "violet-x30-named-motion-gpu-v1", "detector_release_sha256": "a" * 64,
                       "tracker_release_sha256": "b" * 64,
                       "slots": {"probe": "c" * 64, "main": "d" * 64, "detected": "e" * 64, "reference": "f" * 64}}
            hashes = {det_release: "a" * 64, sam_release: "b" * 64, python: "0" * 64}
            with (patch.object(gpu, "reviewed_bytes", return_value=json.dumps(profile).encode()),
                  patch.object(gpu, "digest", side_effect=hashes.__getitem__)):
                for slot, release, launcher in (
                    ("main", det_release, manifest.with_name("invoke_detector.py")),
                    ("detected", sam_release, gpu.object_motion_manifest().with_name("invoke.py")),
                ):
                    folder = gpu.NAMED_MOTION_ROOT / slot
                    binding = folder / "input/binding.json"
                    hashes[binding] = profile["slots"][slot]
                    command = [str(python), "-I", "-B", str(launcher), str(binding.parent),
                               hashes[binding], str(release), hashes[release], str(folder / "gpu-v1")]
                    record = dict(build_receipt=manifest, command=command, physical_cores=4, gpu={})
                    gpu.admit_candidate(record)
                    self.assertEqual(record["gpu"]["motion_slot"], slot)
                    with self.assertRaisesRegex(ValueError, "exact reviewed invocation"):
                        gpu.admit_candidate(record | {"command": [*command[:-1], "/tmp/unregistered"]})
                    hashes[binding] = "0" * 64
                    with self.assertRaisesRegex(ValueError, "inputs differ"):
                        gpu.admit_candidate(record)

    def test_x35_lexical_grounding_pins_slots_manifests_prompts_and_engines(self):
        with TemporaryDirectory() as temp:
            root = Path(temp)
            x35_dir = root / "experiments/X-35"
            x35_dir.mkdir(parents=True)
            manifest = x35_dir / "gpu.json"
            launcher = x35_dir / "invoke_gpu.py"
            protocol = x35_dir / "protocol.md"
            model_manifest = root / "models/manifests/m1.json"
            model_manifest.parent.mkdir(parents=True)
            launcher.write_text("#!/usr/bin/python3\n")
            protocol.write_text("# X-35\n")
            model_manifest.write_text('{"id":"m1"}\n')
            engine_bin = root / "engine-bin"
            engine_bin.write_bytes(b"engine")
            x35_root = root / "x35-runs"
            x35_root.mkdir()
            prompts_dev = x35_root / "prompts_dev.json"
            prompts_confirm = x35_root / "prompts_confirm.json"
            prompts_dev.write_text('{"split":"dev"}\n')
            prompts_confirm.write_text('{"split":"confirm"}\n')
            profile = {
                "schema": "violet-x35-lexical-gpu-v1",
                "slots": ["dev-qwen05b", "confirm"],
                "prompts_sha256": {
                    "dev": gpu.digest(prompts_dev),
                    "confirm": gpu.digest(prompts_confirm),
                },
                "engines": {
                    "eng1": {"binary": str(engine_bin), "sha256": gpu.digest(engine_bin)},
                },
                "manifests": {
                    "m1": {
                        "path": "models/manifests/m1.json",
                        "sha256": gpu.digest(model_manifest),
                        "engine": "eng1",
                    },
                },
            }
            manifest.write_text(json.dumps(profile))
            python = Path(sys.executable).resolve()
            tracked = {p: p.read_bytes() for p in (manifest, launcher, protocol, model_manifest)}
            with (patch.object(gpu, "ROOT", root), patch.object(gpu, "X35_ROOT", x35_root),
                  patch.object(gpu, "reviewed_bytes", side_effect=tracked.__getitem__)):
                for slot, split_digest in (("dev-qwen05b", gpu.digest(prompts_dev)),
                                           ("confirm", gpu.digest(prompts_confirm))):
                    cmd = [str(python), "-I", "-B", str(launcher), slot, str(x35_root / slot)]
                    record = dict(build_receipt=manifest, command=cmd, physical_cores=4, gpu={})
                    gpu.admit_candidate(record)
                    self.assertEqual(record["gpu"]["profile"], "x35-lexical-grounding")
                    self.assertEqual(record["gpu"]["x35_slot"], slot)
                    self.assertEqual(record["gpu"]["vision_projection_sha256"], split_digest)
                    self.assertIn("models/manifests/m1.json", record["gpu"]["source_sha256"])
                bad_cmd = [str(python), "-I", "-B", str(launcher), "dev-qwen05b", "/tmp/bad"]
                with self.assertRaisesRegex(ValueError, "exact reviewed invocation"):
                    gpu.admit_candidate(dict(build_receipt=manifest, command=bad_cmd, physical_cores=4, gpu={}))
                with self.assertRaisesRegex(ValueError, "exact reviewed invocation"):
                    gpu.admit_candidate(dict(build_receipt=manifest,
                                             command=[str(python), "-I", "-B", str(launcher), "dev-qwen05b",
                                                      str(x35_root / "dev-qwen05b")],
                                             physical_cores=2, gpu={}))
                prompts_dev.write_text('{"split":"tampered"}\n')
                with self.assertRaisesRegex(ValueError, "prompts input differs"):
                    gpu.admit_candidate(dict(build_receipt=manifest,
                                             command=[str(python), "-I", "-B", str(launcher), "dev-qwen05b",
                                                      str(x35_root / "dev-qwen05b")],
                                             physical_cores=4, gpu={}))

    def test_x37_flywheel_pins_train_and_eval_slots(self):
        with TemporaryDirectory() as temp:
            root = Path(temp)
            x37_dir = root / "experiments/X-37"
            x37_dir.mkdir(parents=True)
            manifest = x37_dir / "gpu.json"
            protocol = x37_dir / "protocol.md"
            model_manifest = root / "models/manifests/m1.json"
            model_manifest.parent.mkdir(parents=True)
            protocol.write_text("# X-37\n")
            model_manifest.write_text('{"id":"m1"}\n')
            rust_bin = root / "leonardo-flywheel"
            rust_bin.write_bytes(b"rust-elf")
            engine_bin = root / "engine-bin"
            engine_bin.write_bytes(b"engine")
            x35_root = root / "x35-runs"
            x37_root = root / "x37-runs"
            x35_root.mkdir()
            x37_root.mkdir()
            prompts_dev = x35_root / "prompts_dev.json"
            prompts_confirm = x35_root / "prompts_confirm.json"
            train_flywheel = x37_root / "train_flywheel.json"
            prompts_dev.write_text('{"split":"dev"}\n')
            prompts_confirm.write_text('{"split":"confirm"}\n')
            train_flywheel.write_text('{"split":"train"}\n')
            profile = {
                "schema": "violet-x37-flywheel-rust-gpu-v1",
                "slots": ["train-lora", "dev-qwen15b-k3", "confirm"],
                "binary": str(rust_bin),
                "binary_sha256": gpu.digest(rust_bin),
                "prompts_sha256": {
                    "dev": gpu.digest(prompts_dev),
                    "confirm": gpu.digest(prompts_confirm),
                },
                "train_flywheel_sha256": gpu.digest(train_flywheel),
                "engines": {
                    "eng1": {"binary": str(engine_bin), "sha256": gpu.digest(engine_bin)},
                },
                "manifests": {
                    "m1": {
                        "path": "models/manifests/m1.json",
                        "sha256": gpu.digest(model_manifest),
                        "engine": "eng1",
                    },
                },
            }
            manifest.write_text(json.dumps(profile))
            tracked = {p: p.read_bytes() for p in (manifest, protocol, model_manifest)}
            with (patch.object(gpu, "ROOT", root), patch.object(gpu, "X35_ROOT", x35_root),
                  patch.object(gpu, "X37_ROOT", x37_root),
                  patch.object(gpu, "reviewed_bytes", side_effect=tracked.__getitem__)):
                for slot, proj in (("train-lora", gpu.digest(train_flywheel)),
                                   ("dev-qwen15b-k3", gpu.digest(prompts_dev)),
                                   ("confirm", gpu.digest(prompts_confirm))):
                    cmd = [str(rust_bin), "run-slot", slot, str(x37_root / slot)]
                    record = dict(build_receipt=manifest, command=cmd, physical_cores=4, gpu={})
                    gpu.admit_candidate(record)
                    self.assertEqual(record["gpu"]["profile"], "x37-flywheel")
                    self.assertEqual(record["gpu"]["x37_slot"], slot)
                    self.assertEqual(record["gpu"]["candidate_sha256"], gpu.digest(rust_bin))
                    self.assertEqual(record["gpu"]["vision_projection_sha256"], proj)
                train_flywheel.write_text('{"split":"tampered"}\n')
                with self.assertRaisesRegex(ValueError, "train flywheel input differs"):
                    gpu.admit_candidate(dict(build_receipt=manifest,
                                             command=[str(rust_bin), "run-slot", "train-lora",
                                                      str(x37_root / "train-lora")],
                                             physical_cores=4, gpu={}))
                rust_bin.write_bytes(b"tampered-elf")
                with self.assertRaisesRegex(ValueError, "Rust binary differs"):
                    gpu.admit_candidate(dict(build_receipt=manifest,
                                             command=[str(rust_bin), "run-slot", "confirm",
                                                      str(x37_root / "confirm")],
                                             physical_cores=4, gpu={}))

    def test_x39_colab_eval_pins_checkpoints_slots_and_binary(self):
        with TemporaryDirectory() as temp:
            root = Path(temp)
            x39_dir = root / "experiments/X-39"
            x39_dir.mkdir(parents=True)
            manifest = x39_dir / "gpu.json"
            protocol = x39_dir / "protocol.md"
            protocol.write_text("# X-39\n")
            rust_bin = root / "leonardo-flywheel"
            rust_bin.write_bytes(b"rust-x39-elf")
            engine_bin = root / "engine-bin"
            engine_bin.write_bytes(b"mistralrs")
            x35_root = root / "x35-runs"
            x39_root = root / "x39-runs"
            x35_root.mkdir()
            x39_root.mkdir()
            prompts_dev = x35_root / "prompts_dev.json"
            prompts_confirm = x35_root / "prompts_confirm.json"
            train_v2 = x39_root / "train_flywheel_v2.json"
            prompts_dev.write_text('{"split":"dev"}\n')
            prompts_confirm.write_text('{"split":"confirm"}\n')
            train_v2.write_text('{"split":"train_v2"}\n')
            ckpt05 = x39_root / "ckpt05"
            ckpt15 = x39_root / "ckpt15"
            ckpt05.mkdir()
            ckpt15.mkdir()
            (ckpt05 / "model.safetensors").write_bytes(b"w05")
            (ckpt15 / "model.safetensors").write_bytes(b"w15")
            uqff15 = x39_root / "q8_0-0.uqff"
            uqff15.write_bytes(b"uqff15")
            profile = {
                "schema": "violet-x39-colab-eval-rust-gpu-v1",
                "slots": ["dev-x39-05b-full24-k1", "dev-x39-15b-full-k1", "confirm-x39"],
                "binary": str(rust_bin),
                "binary_sha256": gpu.digest(rust_bin),
                "prompts_sha256": {
                    "dev": gpu.digest(prompts_dev),
                    "confirm": gpu.digest(prompts_confirm),
                },
                "train_flywheel_v2_sha256": gpu.digest(train_v2),
                "colab_checkpoints": {
                    "qwen05b-full24-lora": {
                        "dir": str(ckpt05),
                        "weights_sha256": gpu.digest(ckpt05 / "model.safetensors"),
                        "train_receipt_sha256": "a" * 64,
                    },
                    "qwen15b-full-lora": {
                        "dir": str(ckpt15),
                        "weights_sha256": gpu.digest(ckpt15 / "model.safetensors"),
                        "train_receipt_sha256": "b" * 64,
                        "in_situ_quant": "Q8_0",
                        "uqff_file": str(uqff15),
                        "uqff_sha256": gpu.digest(uqff15),
                    },
                },
                "engines": {
                    "mistralrs-v0.9.5": {"binary": str(engine_bin), "sha256": gpu.digest(engine_bin)},
                },
            }
            manifest.write_text(json.dumps(profile))
            tracked = {p: p.read_bytes() for p in (manifest, protocol)}
            with (patch.object(gpu, "ROOT", root), patch.object(gpu, "X35_ROOT", x35_root),
                  patch.object(gpu, "X39_ROOT", x39_root),
                  patch.object(gpu, "reviewed_bytes", side_effect=tracked.__getitem__)):
                for slot, proj in (("dev-x39-05b-full24-k1", gpu.digest(prompts_dev)),
                                   ("confirm-x39", gpu.digest(prompts_confirm))):
                    cmd = [str(rust_bin), "run-slot", slot, str(x39_root / slot)]
                    record = dict(build_receipt=manifest, command=cmd, physical_cores=4, gpu={})
                    gpu.admit_candidate(record)
                    self.assertEqual(record["gpu"]["profile"], "x39-colab-eval")
                    self.assertEqual(record["gpu"]["x39_slot"], slot)
                    self.assertEqual(record["gpu"]["vision_projection_sha256"], proj)
                    self.assertEqual(record["gpu"]["colab_checkpoint_sha256"]["qwen15b-full-lora"],
                                     gpu.digest(ckpt15 / "model.safetensors"))
                    self.assertEqual(record["gpu"]["colab_checkpoint_uqff_sha256"]["qwen15b-full-lora"],
                                     gpu.digest(uqff15))
                uqff15.write_bytes(b"tampered-uqff15")
                with self.assertRaisesRegex(ValueError, "UQFF differs"):
                    gpu.admit_candidate(dict(build_receipt=manifest,
                                             command=[str(rust_bin), "run-slot", "confirm-x39",
                                                      str(x39_root / "confirm-x39")],
                                             physical_cores=4, gpu={}))
                (ckpt15 / "model.safetensors").write_bytes(b"tampered-w15")
                with self.assertRaisesRegex(ValueError, "checkpoint weights differ"):
                    gpu.admit_candidate(dict(build_receipt=manifest,
                                             command=[str(rust_bin), "run-slot", "confirm-x39",
                                                      str(x39_root / "confirm-x39")],
                                             physical_cores=4, gpu={}))

    def test_x41_menu_pins_slots_uqff_and_binary(self):
        with TemporaryDirectory() as temp:
            root = Path(temp)
            x41_dir = root / "experiments/X-41"
            x41_dir.mkdir(parents=True)
            manifest = x41_dir / "gpu.json"
            protocol = x41_dir / "protocol.md"
            protocol.write_text("# X-41\n")
            rust_bin = root / "leonardo-flywheel"
            rust_bin.write_bytes(b"rust-x41-elf")
            engine_bin = root / "mistralrs"
            engine_bin.write_bytes(b"mistralrs")
            x41_root = root / "x41-runs"
            x35_root = root / "x35-runs"
            x41_root.mkdir()
            x35_root.mkdir()
            p_dev = x41_root / "prompts_x41_dev.json"
            p_confirm = x41_root / "prompts_x41_confirm.json"
            p_legacy = x35_root / "prompts_dev.json"
            p_dev.write_text('{"split":"x41_dev"}\n')
            p_confirm.write_text('{"split":"x41_confirm"}\n')
            p_legacy.write_text('{"split":"dev"}\n')
            model_dir = x41_root / "model"
            model_dir.mkdir()
            (model_dir / "model.safetensors").write_bytes(b"weights")
            uqff = x41_root / "q8_0-0.uqff"
            uqff.write_bytes(b"uqff")
            profile = {
                "schema": "violet-x41-menu-gpu-v1",
                "slots": ["x41-smoke", "x41-dev", "x41-legacy-dev", "x41-confirm"],
                "binary": str(rust_bin),
                "binary_sha256": gpu.digest(rust_bin),
                "deadline_ms": 2500,
                "max_seqs": 4,
                "prefix_cache_n": 16,
                "kv_tokens": 2048,
                "engine_bin": str(engine_bin),
                "engine_sha256": gpu.digest(engine_bin),
                "model_id": "x39-15b-full-k1-q8_0",
                "model_dir": str(model_dir),
                "merged_weights_sha256": gpu.digest(model_dir / "model.safetensors"),
                "uqff_file": str(uqff),
                "uqff_sha256": gpu.digest(uqff),
                "prompts_paths": {
                    "x41_dev": str(p_dev),
                    "x41_confirm": str(p_confirm),
                    "legacy_dev": str(p_legacy),
                },
                "prompts_sha256": {
                    "x41_dev": gpu.digest(p_dev),
                    "x41_confirm": gpu.digest(p_confirm),
                    "legacy_dev": gpu.digest(p_legacy),
                },
            }
            manifest.write_text(json.dumps(profile))
            tracked = {p: p.read_bytes() for p in (manifest, protocol)}
            with (patch.object(gpu, "ROOT", root), patch.object(gpu, "X41_ROOT", x41_root),
                  patch.object(gpu, "reviewed_bytes", side_effect=tracked.__getitem__)):
                for slot, proj in (("x41-smoke", gpu.digest(p_dev)),
                                   ("x41-dev", gpu.digest(p_dev)),
                                   ("x41-legacy-dev", gpu.digest(p_legacy)),
                                   ("x41-confirm", gpu.digest(p_confirm))):
                    cmd = [str(rust_bin), "run-slot", slot, str(x41_root / slot)]
                    record = dict(build_receipt=manifest, command=cmd, physical_cores=4, gpu={})
                    gpu.admit_candidate(record)
                    self.assertEqual(record["gpu"]["profile"], "x41-menu")
                    self.assertEqual(record["gpu"]["x41_slot"], slot)
                    self.assertEqual(record["gpu"]["vision_projection_sha256"], proj)
                uqff.write_bytes(b"tampered-uqff")
                with self.assertRaisesRegex(ValueError, "UQFF file differs"):
                    gpu.admit_candidate(dict(build_receipt=manifest,
                                             command=[str(rust_bin), "run-slot", "x41-confirm",
                                                      str(x41_root / "x41-confirm")],
                                             physical_cores=4, gpu={}))
                rust_bin.write_bytes(b"tampered-rust")
                with self.assertRaisesRegex(ValueError, "Rust binary differs"):
                    gpu.admit_candidate(dict(build_receipt=manifest,
                                             command=[str(rust_bin), "run-slot", "x41-dev",
                                                      str(x41_root / "x41-dev")],
                                             physical_cores=4, gpu={}))

    def test_x46_study_pins_binary_splits_engines_and_nomination(self):
        with TemporaryDirectory() as temp:
            root = Path(temp)
            x46_dir = root / "experiments/X-46"
            x46_dir.mkdir(parents=True)
            manifest = x46_dir / "study_gpu.json"
            protocol = x46_dir / "protocol.md"
            protocol.write_text("# X-46\n")
            rust_bin = root / "leonardo-flywheel"
            rust_bin.write_bytes(b"rust-x46-elf")
            eng_bin = root / "barb_candle"
            eng_bin.write_bytes(b"candle")
            x46_root = root / "x46-runs"
            (x46_root / "manifests").mkdir(parents=True)
            split_man = x46_root / "manifests/confirm256.json"
            split_man.write_text('{"schema":"violet-x46-eval-ladder-manifest-v1"}\n')
            nom = root / "nom.json"
            nom.write_text('{"nominated_arm":"x45-compact-sir-sft1"}\n')
            profile = {
                "schema": "violet-x46-study-rust-gpu-v1",
                "binary": str(rust_bin),
                "binary_sha256": gpu.digest(rust_bin),
                "nomination_path": str(nom),
                "nomination_sha256": gpu.digest(nom),
                "splits": {
                    "confirm256": {
                        "manifest_path": str(split_man),
                        "manifest_sha256": gpu.digest(split_man),
                    }
                },
                "engines": {
                    "barb-candle-cuda": {"binary": str(eng_bin), "sha256": gpu.digest(eng_bin)}
                },
            }
            manifest.write_text(json.dumps(profile))
            tracked = {p: p.read_bytes() for p in (manifest, protocol)}
            with (patch.object(gpu, "ROOT", root), patch.object(gpu, "X46_STUDY_ROOT", x46_root),
                  patch.object(gpu, "reviewed_bytes", side_effect=tracked.__getitem__)):
                cmd = [
                    str(rust_bin), "run-eval-ladder", "--manifest", str(split_man),
                    "--out-dir", str(x46_root / "ladder/confirm256"), "--report-run",
                ]
                record = dict(build_receipt=manifest, command=cmd, physical_cores=4, gpu={})
                gpu.admit_candidate(record)
                self.assertEqual(record["gpu"]["profile"], "x46-study")
                self.assertEqual(record["gpu"]["x46_split"], "confirm256")
                split_man.write_bytes(b"{tampered}\n")
                with self.assertRaisesRegex(ValueError, "split manifest differs"):
                    gpu.admit_candidate(dict(build_receipt=manifest, command=cmd, physical_cores=4, gpu={}))


class DirectedFilmTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        spec = spec_from_file_location("directed_film", gpu.vision_manifest("film").with_suffix(".py"))
        cls.film = module_from_spec(spec)
        spec.loader.exec_module(cls.film)

    @staticmethod
    def wire(value):
        return (json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(",", ":")) + "\n").encode()

    def test_projection_binds_order_and_reused_assets(self):
        with TemporaryDirectory() as directory:
            root = Path(directory)
            projection = root / "projection"
            projection.mkdir()
            for index in range(8):
                (projection / f"c{index:04d}.png").write_bytes(self.film.CONTACT_HEADER + bytes([index]))
            rows = []
            for mode in ("generic", "targeted", "direct"):
                for source_index, source in enumerate(("9", "7")):
                    for case in ([None] if mode == "generic" else range(3)):
                        for window in range(4):
                            path = projection / f"c{source_index * 4 + window:04d}.png"
                            rows.append(dict(id=f"w{len(rows):04d}", mode=mode, source_id=source,
                                             case_id=None if case is None else sha256(f"{source}-{case}".encode()).hexdigest(),
                                             window_id=f"c{window}", start_ms=window * 4, end_ms=window * 4 + 4,
                                             sample_ms=list(range(window * 4, window * 4 + 4)), file=path.name,
                                             sha256=gpu.digest(path), bytes=path.stat().st_size, prompt=f"{mode} prompt"))
            manifest = projection / "manifest.json"
            registration = root / "nextgqa-directed.json"

            def stage(entries):
                manifest.write_bytes(self.wire(dict(schema="violet-nextgqa-directed-vision-v1",
                                                    cohort_sha256="a" * 64, rows=entries)))
                registration.write_bytes(self.wire(dict(schema="violet-nextgqa-directed-gpu-registration-v1",
                                                        projection_sha256=gpu.digest(manifest), request_count=56)))
                return gpu.digest(registration)

            checksum = stage(rows)
            with (patch.object(self.film, "HERE", root), patch.object(self.film, "DIRECTED_ROOT", root),
                  patch.dict(os.environ, VIOLET_DIRECTED_REGISTRATION_SHA256=checksum)):
                requests, mounts, provenance = self.film.read_directed_project(self.wire)
                self.assertEqual(provenance["registration_sha256"], checksum)
                self.assertEqual(provenance["ordered_ids"], [row["id"] for row in rows])
                self.assertEqual(provenance["request_sha256"], sha256(self.wire(requests)).hexdigest())
                self.assertEqual(mounts[0][0], mounts[8][0])
                self.assertEqual(mounts[8][1], "/inputs/w0008.png")
                manifest.write_bytes(manifest.read_bytes() + b" ")
                with self.assertRaisesRegex(ValueError, "differs from its registration"):
                    self.film.read_directed_project(self.wire)
                for index, changes, detail in (
                        (32, {"case_id": rows[36]["case_id"]}, "case order"),
                        (8, {"file": "../c0000.png"}, "vision identity"),
                        (8, {"prompt": "é" * 801}, "size or prompt"),
                        (0, {"bytes": 1}, "sealed 512-by-512 PNG")):
                    altered = rows.copy()
                    altered[index] = altered[index] | changes
                    with (self.subTest(index=index, changes=tuple(changes)),
                          patch.dict(os.environ, VIOLET_DIRECTED_REGISTRATION_SHA256=stage(altered)),
                          self.assertRaisesRegex(ValueError, detail)):
                        self.film.read_directed_project(self.wire)

    def test_custom_sandbox_prompt_is_directed_only(self):
        row = dict(id="w0008", file="/inputs/w0008.png", sha256="a" * 64, prompt="A targeted request")
        model = SimpleNamespace(PROMPT="The generic request", infer=lambda *_args, **_kwargs: ([], {}, {}))

        def enter(rows, args):
            with (patch.dict(sys.modules, vision=model), patch.object(sys, "argv", ["film.py", *args]),
                  patch.object(sys, "stdin", SimpleNamespace(buffer=io.BytesIO(self.wire(rows))))):
                self.film.sandbox_main()

        enter([row], [self.film.DIRECTED_SANDBOX_FLAG])
        enter([row | {"prompt": model.PROMPT}], [])
        with self.assertRaisesRegex(ValueError, "invalid film sandbox row"):
            enter([row], [])
        with self.assertRaisesRegex(ValueError, "invalid film group order"):
            enter([row, row], [self.film.DIRECTED_SANDBOX_FLAG])
        with self.assertRaisesRegex(ValueError, "request exceeds its bound"):
            enter([row | {"prompt": "x" * 8192}], [self.film.DIRECTED_SANDBOX_FLAG])


if __name__ == "__main__":
    unittest.main()
