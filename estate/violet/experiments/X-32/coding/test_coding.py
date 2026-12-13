import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from driver import Archive, direct_resolution
from propose import DCODER, MODELS, QWEN, code_from, digest, encode, read_public


class CodingTests(unittest.TestCase):
    def test_whole_definition_and_repair_use_only_emitted_source(self):
        body = "fn add(a: i64, b: i64) -> i64 { a + b }\n"
        self.assertEqual(code_from(QWEN, {"kind": "function"}, f"```rust\n{body}```\ncommentary"), body)
        source = 'fn main() { println!("3"); }\n'
        self.assertEqual(code_from(DCODER, {"kind": "program"}, source), source)

    def test_diffusion_function_uses_the_published_completion_boundary(self):
        prompt = "fn degree(nodes: &[usize]) -> usize {\n"
        body = "    if nodes.is_empty() {\n        return 0;\n    }\n    nodes.len()"
        raw = body + "\n}\n\nfn unrelated() {}"
        case = {"kind": "function", "prompt": prompt}
        self.assertEqual(code_from(DCODER, case, raw), prompt + body + "\n}\n")

    def test_public_projection_refuses_grader_fields(self):
        with TemporaryDirectory() as folder:
            path = Path(folder) / "roster.jsonl"
            row = {"id": "addition", "kind": "function", "prompt": "fn plus_one(x: i64) -> i64 {\n"}
            data = encode(row)
            path.write_bytes(data)
            self.assertEqual(read_public(path, digest(data)), [row])
            other = encode(row | {"expected": "hidden"})
            path.write_bytes(other)
            with self.assertRaises(ValueError):
                read_public(path, digest(other))

    def test_frozen_candidate_tampering_is_rejected(self):
        with TemporaryDirectory() as folder:
            path = Path(folder)
            public = {"id": "fixture", "kind": "program", "prompt": "Public task"}
            public_data = encode(public)
            source = "fn main() {}\n"
            payload = encode({"id": "fixture", "kind": "program", "source": source})
            native = b'{}\n'
            arms = {}
            for model in MODELS:
                folder = path / model
                (folder / "candidates").mkdir(parents=True)
                (folder / "native.jsonl").write_bytes(native)
                (folder / "public.jsonl").write_bytes(public_data)
                (folder / "candidates/fixture.json").write_bytes(payload)
                arms[model] = {"native_sha256": digest(native), "inference_input_sha256": digest(public_data),
                               "cases": {"fixture": {"status": "delivered", "candidate_sha256": digest(payload),
                                                     "source_sha256": digest(source.encode())}}}
            receipt = {"schema": "violet/x32-coding-proposals/v1", "public_sha256": digest(public_data),
                       "ordered_ids": ["fixture"], "arms": arms}
            run = encode(receipt)
            (path / "receipt.json").write_bytes(run)
            archive = Archive(path, digest(run), digest(public_data), [public])
            self.assertEqual(archive.candidate(QWEN, public)[0], payload)
            changed = json.loads(payload) | {"source": "fn main() { panic!(); }\n"}
            (path / QWEN / "candidates/fixture.json").write_bytes(encode(changed))
            with self.assertRaises(ValueError):
                archive.candidate(QWEN, public)

    def test_first_passing_control_resolves_order_and_missing_evidence(self):
        first = {"verdict": "pass", "candidate_sha256": "first"}
        second = {"verdict": "pass", "candidate_sha256": "second"}
        failed = {"verdict": "fail"}
        unknown = {"verdict": "unknown"}
        self.assertEqual(direct_resolution([first, second]), {"status": "accepted", "proposal_sha256": "first"})
        self.assertEqual(direct_resolution([unknown, second]), {"status": "accepted", "proposal_sha256": "second"})
        self.assertEqual(direct_resolution([failed, failed]), {"status": "rejected"})
        self.assertEqual(direct_resolution([failed, unknown]), {"status": "unresolved"})


if __name__ == "__main__":
    unittest.main()
