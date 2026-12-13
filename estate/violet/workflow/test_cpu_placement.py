"""Test CPU placement and accounting with a controlled topology and cgroup."""
from importlib.machinery import SourceFileLoader
from importlib.util import module_from_spec, spec_from_loader
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

RUNNER = Path(__file__).resolve().with_name("run-cpu")
SPEC = spec_from_loader("run_cpu", SourceFileLoader("run_cpu", str(RUNNER)))
CPU = module_from_spec(SPEC)
SPEC.loader.exec_module(CPU)


class CpuPlacementTest(unittest.TestCase):
    def setUp(self):
        directory = Path(self.enterContext(TemporaryDirectory()))
        self.topology = directory / "cpu"
        for cpu, (package, core) in enumerate(((0, 0), (0, 1), (1, 0), (0, 0),
                                                (0, 1), (1, 0), (1, 1))):
            topology = self.topology / f"cpu{cpu}" / "topology"
            topology.mkdir(parents=True)
            (topology / "physical_package_id").write_text(str(package))
            (topology / "core_id").write_text(str(core))
        self.affinity = {2, 3, 4, 5}
        self.receipt = directory / "receipt.json"
        self.cancel = directory / "cancel"
        self.cgroup = directory / "cgroup"
        self.leaf = self.cgroup / CPU.UNIT
        self.leaf.mkdir(parents=True)
        for key, value in {"memory.max": "16000000000", "memory.swap.max": "0",
                           "cpu.max": "max 100000", "cpu.weight": "10", "io.weight": "default 10",
                           "memory.peak": "800000", "memory.events": "oom 0\noom_kill 0"}.items():
            (self.leaf / key).write_text(value)
        self.cpu_stat = self.leaf / "cpu.stat"
        self.cpu_stat.write_text("usage_usec 120\nuser_usec 80\nsystem_usec 40\n")
        membership = directory / "membership"
        membership.write_text(f"0::/{CPU.UNIT}\n")
        select = CPU.physical_core_cpus
        self.enterContext(patch.object(CPU, "physical_core_cpus",
                                       side_effect=lambda allowed, count: select(allowed, count, self.topology)))
        self.enterContext(patch.object(CPU, "CGROOT", self.cgroup))
        self.enterContext(patch.object(CPU, "Path", return_value=membership))
        self.enterContext(patch.object(CPU.os, "nice", return_value=10))
        self.enterContext(patch.object(CPU.os, "getenv", return_value=""))
        self.get_affinity = self.enterContext(
            patch.object(CPU.os, "sched_getaffinity", side_effect=lambda _: self.affinity))
        self.set_affinity = self.enterContext(patch.object(CPU.os, "sched_setaffinity"))
        self.command = self.enterContext(patch.object(CPU, "run_command", return_value=(0, None)))

    def run_worker(self, **placement):
        policy = json.loads(CPU.POLICY.read_text())
        self.receipt.write_text(json.dumps(dict(policy=policy, command=["candidate"], **placement)))
        code = CPU.worker(self.receipt, self.cancel)
        return code, json.loads(self.receipt.read_text())

    def test_distinct_socket_core_pairs_from_allowed_siblings(self):
        result = CPU.physical_core_cpus(self.affinity, 3)
        self.assertEqual(result, [
            {"cpu": 2, "package_id": 1, "core_id": 0},
            {"cpu": 3, "package_id": 0, "core_id": 0},
            {"cpu": 4, "package_id": 0, "core_id": 1},
        ])

    def test_request_exceeding_allowed_cores_never_runs_candidate(self):
        code, result = self.run_worker(physical_cores=4)
        self.assertEqual(code, 125)
        self.assertEqual(result["status"], "error")
        self.assertIn("only 3 are available", result["error"])
        self.assertEqual(result["cpu_placement"]["allowed_cpus"], [2, 3, 4, 5])
        self.set_affinity.assert_not_called()
        self.command.assert_not_called()

    def test_affinity_readback_mismatch_never_runs_candidate(self):
        self.get_affinity.side_effect = [self.affinity, {3, 4}]
        code, result = self.run_worker(physical_cores=2)
        self.assertEqual(code, 125)
        self.assertIn("CPU affinity readback", result["error"])
        self.assertEqual(result["cpu_placement"]["effective_cpus"], [3, 4])
        self.command.assert_not_called()

    def test_verified_placement_and_cpu_usage_readback(self):
        def run(command, cancel):
            self.set_affinity.assert_called_once_with(0, {2, 3})
            self.cpu_stat.write_text("usage_usec 3000120\nuser_usec 3000080\nsystem_usec 40\n")
            return 0, None

        self.command.side_effect = run
        self.get_affinity.side_effect = [self.affinity, {2, 3}]
        with patch.object(CPU.time, "monotonic", side_effect=[10, 12]):
            code, result = self.run_worker(physical_cores=2)
        self.assertEqual(code, 0)
        self.assertEqual(result["cpu_placement"]["effective_cpus"], [2, 3])
        self.assertEqual(result["effective"]["available_cpus"], 2)
        self.assertEqual(result["command_cpu"],
                         dict(usage_usec_before=120, usage_usec_after=3000120, elapsed_seconds=2,
                              usage_usec=3000000, core_equivalents=1.5))
        self.assertEqual(result["elapsed_seconds"], 2)

    def test_no_flag_and_unavailable_accounting_preserve_exit(self):
        self.cpu_stat.unlink()
        self.command.return_value = (17, None)
        code, result = self.run_worker()
        self.assertEqual(code, 17)
        self.assertEqual(result["status"], "failed")
        self.assertEqual(result["effective"]["available_cpus"], len(self.affinity))
        self.assertNotIn("cpu_placement", result)
        self.assertIsNone(result["command_cpu"]["usage_usec"])
        self.assertIsNone(result["command_cpu"]["core_equivalents"])
        self.assertIn("cpu.stat usage_usec", result["command_cpu"]["error"])
        self.set_affinity.assert_not_called()

    def test_gpu_launcher_rejects_cpu_only_option(self):
        result = subprocess.run([sys.executable, "-B", RUNNER.with_name("run-gpu"),
                                 "--physical-cores", "2", "--", "candidate"],
                                capture_output=True, text=True)
        self.assertEqual(result.returncode, 2)
        self.assertIn("unrecognized arguments: --physical-cores", result.stderr)


if __name__ == "__main__":
    unittest.main()
