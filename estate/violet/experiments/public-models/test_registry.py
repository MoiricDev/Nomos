import hashlib
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from registry import acquire, baseline, fork, verify


class CheckpointIsolation(unittest.TestCase):
    def test_independent_fork_and_corrupted_cache(self):
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            cache = root / "upstream"
            cache.mkdir()
            data = b"original"
            (cache / "test.pt").write_bytes(b"bad-file")
            bundle = {"id": "toy", "revision": "a" * 40, "repository": "owner/name",
                      "license": "test", "implementation": "test",
                      "files": [{"path": "test.pt", "bytes": len(data), "sha256": hashlib.sha256(data).hexdigest()}]}
            with self.assertRaises(ValueError):
                acquire(root, bundle, cache)
            parent = baseline(root, bundle)
            self.assertFalse(parent.exists())
            (cache / "test.pt").write_bytes(data)
            acquire(root, bundle, cache)
            try:
                variant = fork(root, bundle, "study-01")
                (variant / "test.pt").write_bytes(b"modified")
                self.assertEqual((parent / "test.pt").read_bytes(), data)
                verify(parent, bundle)
                with self.assertRaises(FileExistsError):
                    fork(root, bundle, "study-01")
                self.assertEqual((variant / "test.pt").read_bytes(), b"modified")
                with self.assertRaises(ValueError):
                    fork(root, bundle, "../escape")
                parent.chmod(0o755)
                (parent / "unexpected.json").write_text("{}")
                with self.assertRaises(ValueError):
                    verify(parent, bundle)
            finally:
                parent.chmod(0o755)


if __name__ == "__main__":
    unittest.main()
