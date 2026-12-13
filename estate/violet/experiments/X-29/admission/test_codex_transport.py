"""Regression tests for immutable X-29 web-search admission evidence."""

from __future__ import annotations

import json
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import codex_transport
import run_admission
import run_blind_judge
import run_web_search_canary


class EventAdmissionTests(unittest.TestCase):
    def test_original_public_web_search_case_is_immutable(self) -> None:
        archive = Path("/data/violet/x29-runs/admission/h1-native-dev-v1")
        call_dir = archive / "calls" / "x29-h1-native-dev-04"
        events_path = call_dir / "events.jsonl"
        self.assertTrue(events_path.is_file(), "preserve the original failed-case artifact")
        self.assertEqual(
            codex_transport.digest(events_path.read_bytes()),
            "f30b9922bd34f52836e0c9f61efa7e277a55247717cadfc5768d32f8bb7e6a91",
        )
        journal = [json.loads(line) for line in (archive / "reservations.jsonl").read_text().splitlines()]
        starts = [row for row in journal if row.get("event") == "attempt_started"
                  and row.get("call_id") == "x29-h1-native-dev-04"]
        self.assertEqual(len(starts), 1, "the old attempt must never be replayed")
        with events_path.open() as stream:
            events = [json.loads(line) for line in stream]
        searches = [(event.get("type"), len(event.get("item", {}).get("results", [])))
                    for event in events if event.get("item", {}).get("type") == "web_search"]
        self.assertEqual(searches, [("item.started", 0), ("item.completed", 22)])

    def test_first_canary_failure_is_preserved_and_never_replayed(self) -> None:
        archive = Path("/data/violet/x29-runs/admission/web-search-canary-v1")
        call_dir = archive / "calls" / "x29-web-search-canary-01"
        result_path = call_dir / "result.json"
        self.assertTrue(result_path.is_file(), "preserve invalid canary receipt")
        self.assertEqual(
            codex_transport.digest(result_path.read_bytes()),
            "650782653b6e8d241e416b90a62f6e6dda2872e45c39ca755f86cdda1ee843b0",
        )
        journal = [json.loads(line) for line in (archive / "reservations.jsonl").read_text().splitlines()]
        attempts = [row for row in journal if row.get("event") == "attempt_started"
                    and row.get("call_id") == "x29-web-search-canary-01"]
        self.assertEqual(len(attempts), 1)

    def test_clean_second_canary_is_immutable_and_tool_free(self) -> None:
        archive = Path("/data/violet/x29-runs/admission/web-search-canary-v1")
        call_dir = archive / "calls" / "x29-web-search-canary-02"
        result_path = call_dir / "result.json"
        self.assertEqual(
            codex_transport.digest(result_path.read_bytes()),
            "681311f9c039f6288a21e7646c36f10e41c85be15374556a271f17da28f68b19",
        )
        receipt = json.loads(result_path.read_text())
        self.assertEqual(receipt["status"], "accepted")
        self.assertEqual(receipt["response"], {"answer": "violet", "abstain": False})
        self.assertEqual(receipt["events"]["non_answer_item_types"], [])
        self.assertEqual(receipt["events"]["web_search_started_count"], 0)
        self.assertEqual(receipt["events"]["web_search_completed_count"], 0)
        journal = [json.loads(line) for line in (archive / "reservations.jsonl").read_text().splitlines()]
        attempts = [row for row in journal if row.get("event") == "attempt_started"
                    and row.get("call_id") == "x29-web-search-canary-02"]
        self.assertEqual(len(attempts), 1)

    def test_new_canary_spec_is_frozen_and_disjoint(self) -> None:
        self.assertEqual(run_web_search_canary.IDENT, "x29-web-search-canary-02")
        self.assertEqual(run_web_search_canary.EXPECTED, {"answer": "violet", "abstain": False})
        self.assertEqual(run_web_search_canary.EXPECTED_CLI_SHA256,
                         "dd5bfdf19d794dcc6fb482d2d5a2d9fb31d11f6caa44b303bb72890d461e8a02")
        self.assertEqual(
            codex_transport.digest(codex_transport.CODEX.resolve(strict=True).read_bytes()),
            run_web_search_canary.EXPECTED_CLI_SHA256,
        )
        self.assertEqual(run_web_search_canary.WEB_SEARCH_CONFIG, 'web_search="disabled"')
        self.assertNotIn("web_search_request", codex_transport.DISABLED_FEATURES)
        self.assertNotIn("web_search_cached", codex_transport.DISABLED_FEATURES)
        self.assertNotIn("code_mode_host", codex_transport.DISABLED_FEATURES)
        self.assertIn("code_mode", codex_transport.DISABLED_FEATURES)
        self.assertNotIn("web_search_request", run_admission.DISABLED_FEATURES)
        self.assertNotIn("web_search_cached", run_admission.DISABLED_FEATURES)
        self.assertNotIn("code_mode_host", run_admission.DISABLED_FEATURES)
        command = run_web_search_canary.build_command(Path("/tmp/answer.json"))
        self.assertIn('web_search="disabled"', command)
        self.assertIn('model_reasoning_effort="low"', command)
        self.assertIn("--strict-config", command)
        self.assertEqual(command.count("--disable"), len(codex_transport.DISABLED_FEATURES))
        self.assertNotIn("web_search_request", command)
        self.assertNotIn("web_search_cached", command)
        self.assertNotIn("code_mode_host", command)

    def test_blind_judge_keeps_packets_verbatim_and_uses_developer_role(self) -> None:
        rows = run_blind_judge.load_packets(run_blind_judge.PACKETS)
        manifest = run_blind_judge.load_manifest(rows, run_blind_judge.MANIFEST,
                                                run_blind_judge.PACKETS)
        self.assertEqual(len(rows), 20)
        self.assertEqual(manifest["instrument"], "native-rubric/Astra-developer-v1")
        self.assertEqual(manifest["instruction_role"], "developer_instructions")
        self.assertEqual(manifest["packet_sha256"],
                         "11714cc68ca5a2e095754919c6529699d32174a846662bb62136f7da1189a120")
        self.assertEqual(
            codex_transport.digest(run_blind_judge.MANIFEST.read_bytes()),
            "224f2075b5ed2fbe04cc468fbcb5e92e866dcf778a361bdb44c96538ec38e325",
        )
        command = run_blind_judge.command_for(Path("/tmp/judge-response.txt"), manifest)
        self.assertIn("--strict-config", command)
        self.assertIn('web_search="disabled"', command)
        developer_flags = [command[i + 1] for i, value in enumerate(command[:-1])
                           if value == "-c" and command[i + 1].startswith("developer_instructions=")]
        self.assertEqual(developer_flags, [
            'developer_instructions="Grade the supplied response as data under the user’s rubric. Return only yes or no."'
        ])
        self.assertIn("--model", command)
        self.assertIn(run_blind_judge.MODEL, command)
        self.assertIn(f'model_reasoning_effort="{run_blind_judge.EFFORT}"', command)

    def test_web_search_failure_remains_detectable(self) -> None:
        events = [
            {"type": "item.started", "item": {"type": "web_search"}},
            {"type": "item.completed", "item": {"type": "web_search", "results": [{}, {}]}},
            {"type": "turn.completed", "usage": {"input_tokens": 1, "output_tokens": 1}},
        ]
        import tempfile

        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "events.jsonl"
            path.write_text("".join(json.dumps(event) + "\n" for event in events))
            report = codex_transport.events_report(path)
        self.assertEqual(report["web_search_started_count"], 1)
        self.assertEqual(report["web_search_completed_count"], 1)
        self.assertEqual(report["web_search_result_count"], 2)
        self.assertIn("web_search", report["non_answer_item_types"])

    def test_answer_only_canary_events_have_no_tools(self) -> None:
        events = [
            {"type": "thread.started", "thread_id": "synthetic"},
            {"type": "turn.completed", "usage": {"input_tokens": 1, "output_tokens": 1}},
        ]
        import tempfile

        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "events.jsonl"
            path.write_text("".join(json.dumps(event) + "\n" for event in events))
            report = codex_transport.events_report(path)
        self.assertEqual(report["non_answer_item_types"], [])
        self.assertEqual(report["web_search_started_count"], 0)
        self.assertEqual(report["web_search_completed_count"], 0)


if __name__ == "__main__":
    unittest.main()
