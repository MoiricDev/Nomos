"""Regression coverage for automated qualification and failure recovery."""
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import gpu_ready as ready


class ReadinessTests(unittest.TestCase):
    def test_cache_is_reused_revalidated_and_rebuilt_for_changed_identity(self):
        with TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "policy.json").write_text('{"gpu_operating_mib": 3584}')
            runs = []

            def qualify(path, toolkit, *, x50_inference):
                runs.append(path)
                (path / "gate.json").write_text(json.dumps({"valid": True, "x50": x50_inference}))

            def verify(record, path, *, x50_inference):
                receipt = json.loads(path.read_text())
                if not receipt["valid"] or receipt["x50"] != x50_inference:
                    raise ValueError("bad proof")

            with (patch.object(ready, "prepare_probe"),
                  patch.object(ready.gpu, "HERE", root),
                  patch.object(ready.gpu, "hardware_identity", return_value={"hard_mib": 3584}),
                  patch.object(ready.gpu, "toolkit_identity", return_value={"nvrtc_sha256": "first"}),
                  patch.object(ready.gpu, "probe_identity", return_value={"probe": "example"}),
                  patch.object(ready.gpu, "runner_digest", return_value="runner"),
                  patch.object(ready.gpu, "verify_gate", side_effect=verify)):
                first = ready.ensure(root, root, None, qualify)
                self.assertEqual(ready.ensure(root, root, None, qualify), first)
                self.assertEqual(len(runs), 1)
                first.write_text('{"valid": false}')
                second = ready.ensure(root, root, None, qualify)
                self.assertNotEqual(second, first)
                with patch.object(ready.gpu, "toolkit_identity", return_value={"nvrtc_sha256": "second"}):
                    third = ready.ensure(root, root, None, qualify)
                self.assertNotEqual(third.parent.parent, second.parent.parent)
                self.assertEqual(len(runs), 3)
                x50 = ready.ensure(root, root, None, qualify, x50_inference=True)
                self.assertNotEqual(x50, second)
                self.assertEqual(ready.ensure(root, root, None, qualify, x50_inference=True), x50)
                self.assertEqual(len(runs), 4)


if __name__ == "__main__":
    unittest.main()
