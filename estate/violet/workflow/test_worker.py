"""Exercise the real Fedora user service with a short, CPU-only foreground job."""
import json
import os
from pathlib import Path
import signal
import socket
import subprocess
import sys
from tempfile import TemporaryDirectory
import time
import unittest

RUNNER = Path(__file__).resolve().with_name("run-cpu")
GPU = RUNNER.with_name("run-gpu")


class WorkerTest(unittest.TestCase):
    def test_external_observer_reports_physical_device_and_releases_slot(self):
        # NVML inventory only. This path never opens a CUDA context.
        args = ["systemd-run", "--user", "--quiet", "--wait", "--collect", "--pipe",
                "--unit=violet-research.service", "--slice=violet.slice",
                "-p", "MemoryMax=15932891136", "-p", "MemorySwapMax=0", "-p", "Nice=10",
                "-p", "CPUWeight=10", "-p", "IOWeight=10", "-p", "IOSchedulingClass=idle",
                "-E", "CUDA_VISIBLE_DEVICES=", sys.executable, "-B", __file__, "--observe-only"]
        subprocess.run(args, check=True)

    def test_interrupt_releases_singleton_and_preserves_receipts(self):
        with TemporaryDirectory() as work:
            directory = Path(work)
            receipt, marker = directory / "first.json", directory / "started"
            command = [sys.executable, "-c",
                       "import pathlib, sys, time; pathlib.Path(sys.argv[1]).touch(); time.sleep(6)",
                       str(marker)]
            with subprocess.Popen([RUNNER, "--receipt", receipt, "--", *command],
                                  start_new_session=True) as first:
                deadline = time.monotonic() + 4
                while not marker.exists() and first.poll() is None and time.monotonic() < deadline:
                    time.sleep(0.02)
                self.assertTrue(marker.exists(), "test worker could not acquire the unit")
                collision = subprocess.run([RUNNER, "--receipt", directory / "busy.json", "--",
                                            "touch", directory / "overlap"], capture_output=True)
                self.assertNotEqual(collision.returncode, 0)
                self.assertFalse((directory / "overlap").exists())
                gpu_busy = directory / "gpu-busy.json"
                gpu = subprocess.run([GPU, "--qualify", "512", "--allocator", "sync",
                                      "--receipt", gpu_busy], capture_output=True)
                self.assertNotEqual(gpu.returncode, 0)
                self.assertEqual(json.loads(gpu_busy.read_text())["status"], "launch_failed")
                self.assertFalse((directory / "probe.jsonl").exists())
                os.killpg(first.pid, signal.SIGINT)
                self.assertEqual(first.wait(timeout=5), 130)

            result = json.loads(receipt.read_text())
            self.assertEqual(result["status"], "interrupted")
            self.assertEqual(result["interrupt_requested"], signal.SIGINT)
            self.assertGreater(result["effective"]["effective_ram_bytes"], 0)
            self.assertLessEqual(result["effective"]["effective_ram_bytes"], 16_000_000_000)
            self.assertEqual(int(result["effective"]["memory.max"]), 16_000_000_000)
            self.assertTrue(all(v.split()[0] == "max" for v in result["effective"]["cpu_hierarchy"].values()))
            self.assertEqual(result["effective"]["memory.swap.max"], "0")
            self.assertEqual(result["effective"]["cuda_visible"], "")
            failed = subprocess.run([RUNNER, "--receipt", directory / "failed.json", "--",
                                     sys.executable, "-c", "raise SystemExit(17)"])
            self.assertEqual(failed.returncode, 17)
            reused = subprocess.run([RUNNER, "--receipt", receipt, "--", "touch", directory / "reused"],
                                    capture_output=True)
            self.assertNotEqual(reused.returncode, 0)
            self.assertFalse((directory / "reused").exists())
            self.assertEqual(json.loads(receipt.read_text()), result)


def observe_only():
    import gpu_worker as gpu
    group = next(line[3:] for line in Path("/proc/self/cgroup").read_text().splitlines()
                 if line.startswith("0::/"))
    info = gpu.device()
    record = dict(cgroup=group, gpu=info, policy=json.loads(RUNNER.with_name("policy.json").read_text()))
    with TemporaryDirectory() as tmp, gpu.observe(record, Path(tmp)) as path:
        with socket.socket(socket.AF_UNIX) as client:
            client.settimeout(8)
            client.connect(path)
            with client.makefile("r") as stream:
                uuid, bdf, driver, free, total, _, observer_group = stream.readline().strip().split(",")
        if not (uuid == info["uuid"] and bdf.lower() == gpu.BDF and driver == info["driver"]
                and 0 <= int(free) <= int(total) and observer_group == info["observer_cgroup"]):
            raise ValueError("unexpected external observer response")
    if not 0 < info["observer_peak_bytes"] <= gpu.OBSERVER_RAM:
        raise ValueError("observer host memory accounting is outside its allowance")


if __name__ == "__main__" and sys.argv[1:] == ["--observe-only"]:
    observe_only()
elif __name__ == "__main__":
    unittest.main()
