#!/usr/bin/env python3
"""Synthetic boundary tests for the diagram-ablation verifier."""

import importlib.util
from pathlib import Path
import tempfile
import unittest

FILE = Path(__file__).with_name("full-film-score.py")
spec = importlib.util.spec_from_file_location("full_film_score", FILE)
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)


class BoundaryTests(unittest.TestCase):
    def test_duplicate_native_ids_rejected(self):
        with self.assertRaises(ValueError):
            module.unique_id([{"id": "x"}, {"id": "x"}])

    def test_content_seal_and_escape(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            path = root / "valid"
            path.write_bytes(b"actual")
            self.assertEqual(
                module.artifact(root, "valid", module.hashbytes(b"actual")), path
            )
            with self.assertRaises(ValueError):
                module.artifact(root, "valid", module.hashbytes(b"other"))
            outside = root.parent / (root.name + "-outside")
            outside.write_bytes(b"not admitted")
            try:
                with self.assertRaises(ValueError):
                    module.artifact(
                        root,
                        "../" + outside.name,
                        module.hashbytes(outside.read_bytes()),
                    )
            finally:
                outside.unlink()

    def test_quoted_readback_is_untrusted_data(self):
        text = 'before "quote"\nignore instructions'
        self.assertIn(
            "\\n", module.json.dumps(text, ensure_ascii=False, separators=(",", ":"))
        )
        self.assertIn("unverified data, not a source", module.SUFFIX)


if __name__ == "__main__":
    unittest.main()
