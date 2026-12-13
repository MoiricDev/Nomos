"""Local checks for binding hosted calls to sealed local prompt bytes."""

import argparse
import json
from pathlib import Path
import sys
import tempfile
import unittest

from hosted import CASE_DIR, SOURCES, digest, freeze

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "X-29/admission"))
from run_manifest import load_addendum, load_material


def encode_rows(rows):
    return b"".join(json.dumps(row).encode() + b"\n" for row in rows)


class TestHosted(unittest.TestCase):
    def fixture(self, root, *, mismatch=False):
        roster, attempts = [], []
        for number, source in enumerate(SOURCES):
            packet = [{"id": f"case-{number}-{i}", "source_id": source, "prompt": f"prompt-{number}-{i}"}
                      for i in range(8)]
            roster.extend({"case_id": row["id"], "source_id": source} for row in packet)
            attempt = root / f"attempt-{number}"
            attempts.append(attempt)
            output = attempt / CASE_DIR
            output.mkdir(parents=True)
            requests = [{"id": f"{row['id']}.checked", "prompt": row["prompt"]} for row in packet]
            if mismatch and number == 0:
                requests[0]["prompt"] += " "
            files = {}
            for name, raw in (("requests.json", json.dumps(requests).encode()), ("luna.jsonl", encode_rows(packet))):
                (output / name).write_bytes(raw)
                files[f"{CASE_DIR}/{name}"] = {"sha256": digest(raw), "bytes": len(raw)}
            (attempt / "terminal.json").write_text(json.dumps({"attempt": attempt.name,
                "status": "passed", "command_exit": 0, "files": files}))
        args = argparse.Namespace(revision="a" * 40, attempt=attempts, output=root / "hosted")
        for name, raw in (("roster", encode_rows(roster)), ("cards", b"independent source material"),
                          ("scorer", b"independent scorer")):
            path = root / name
            path.write_bytes(raw)
            setattr(args, name, path)
            setattr(args, f"{name}_sha256", digest(raw))
        return args

    def test_all_sealed_requests_are_exact(self):
        with tempfile.TemporaryDirectory() as directory:
            args = self.fixture(Path(directory))
            freeze(args)
            manifest = json.loads((args.output / "manifest.json").read_bytes())
            self.assertEqual(manifest["call_count"], 24)
            self.assertEqual(manifest["reasoning_effort"], "low")
            self.assertEqual(json.loads((args.output / "binding.json").read_bytes())["exact_local_prompt_matches"], 24)
            loaded, calls = load_material(args.output / "manifest.json")
            self.assertEqual(len(calls), 24)
            self.assertEqual(loaded, manifest)
            load_addendum(args.output / "addendum.json", loaded, digest((args.output / "manifest.json").read_bytes()))

    def test_a_sealed_but_different_prompt_is_rejected(self):
        with tempfile.TemporaryDirectory() as directory:
            args = self.fixture(Path(directory), mismatch=True)
            with self.assertRaisesRegex(ValueError, "differs from the local checked request"):
                freeze(args)
            self.assertFalse(args.output.exists())


if __name__ == "__main__":
    unittest.main()
