"""Cross-process lifecycle checks with the Rust reducer and real SQLite commits."""

import argparse
import os
from pathlib import Path
import sqlite3
import tempfile
import unittest

from host import Store, unique_event


class TestStore(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.path = Path(self.temp.name)
        self.store = Store(self.path, BINARY)
        self.source = self.store.put(b"private-independent-source-card")
        self.observation = self.store.put(b"public-inference-input")

    def admit(self, case="one", workflow="video", proposers=("primary",), **kwargs):
        return self.store.admit(case, workflow, self.observation, proposers, "native-verifier", **kwargs)

    def submit(self, effect, data=b"candidate", verdict=None):
        payload = {"status": "delivered", "output_sha256": self.store.put(data)}
        if verdict is not None:
            payload["verdict"] = verdict
        return self.store.run(effect["id"], lambda _: payload)

    def drain(self, callback):
        while pending := self.store.pending():
            # Deliberately reverse worker order to exercise stable selection.
            effect = pending[-1]
            data, verdict = callback(effect)
            self.submit(effect, data, verdict)

    def test_exact_retry_and_independent_authority(self):
        self.assertEqual(self.admit(), "appended")
        self.assertEqual(self.admit(), "duplicate")
        with self.assertRaisesRegex(ValueError, "conflicting event ID"):
            self.admit(proposers=("different",))
        effect = self.store.pending()[0]
        with self.assertRaisesRegex(ValueError, "does not match"):
            self.store.append(unique_event("started", effect["id"], effect={**effect, "module": "wrong"}))
        with self.assertRaisesRegex(ValueError, "invalid or already admitted"):
            self.admit(case="owns-its-grades", proposers=("native-verifier",))
        self.assertEqual(self.store.snapshot()["seq"], 1)

    def test_every_case_replays_and_correction_preserves_history(self):
        self.admit(dependencies=(self.source,))
        self.admit(case="two")
        self.drain(lambda e: (b"proposal", None) if e["role"] == "propose" else (b"report", "pass"))
        original = self.store.snapshot()
        self.assertEqual(Store(self.path, BINARY).snapshot(), original)
        self.store.invalidate(self.source, "support withdrawn")
        self.assertEqual(self.store.snapshot()["cases"]["one"]["resolution"]["status"], "evidence_invalidated")
        self.assertEqual(self.store.snapshot()["cases"]["two"]["resolution"]["status"], "accepted")
        self.assertEqual(self.store.snapshot(at=original["seq"]), original)
        self.admit(case="revision", supersedes="one")
        self.assertEqual(self.store.snapshot()["cases"]["one"]["resolution"], {"status": "superseded", "by": "revision"})
        self.assertEqual(self.store.snapshot()["cases"]["revision"]["resolution"]["status"], "proposing")

    def test_rust_selection_and_video_conflict(self):
        for workflow in ("rust", "video"):
            self.admit(case=workflow, workflow=workflow, proposers=("first", "second"))
        self.drain(lambda e: (e["module"].encode(), None) if e["role"] == "propose" else (b"pass", "pass"))
        cases = self.store.snapshot()["cases"]
        self.assertEqual(cases["video"]["resolution"]["status"], "conflict")
        self.assertEqual(cases["rust"]["resolution"]["proposal_sha256"], self.store.put(b"first"))

    def test_rejected_and_unknown_are_distinct(self):
        self.admit(case="incorrect", workflow="rust")
        self.admit(case="unavailable", workflow="rust")
        self.drain(lambda e: (b"candidate", None) if e["role"] == "propose"
                   else (b"verification-receipt", "fail" if e["case_id"] == "incorrect" else "unknown"))
        cases = self.store.snapshot()["cases"]
        self.assertEqual(cases["incorrect"]["resolution"]["status"], "rejected")
        self.assertEqual(cases["unavailable"]["resolution"]["status"], "unresolved")

    def test_process_dies_after_start_and_hosted_is_never_retried(self):
        self.admit(proposers=("local", "hosted:codex-luna-low"))
        pending = self.store.pending()
        for effect in pending:
            pid = os.fork()
            if pid == 0:
                self.store.run(effect["id"], lambda _: os._exit(71))
                os._exit(2)
            self.assertEqual(os.waitstatus_to_exitcode(os.waitpid(pid, 0)[1]), 71)
        self.assertEqual(len(self.store.recover()["running"]), 2)
        recovered = self.store.recover(confirmed_stopped=True)
        self.assertEqual(len(recovered["pending"]), 1)
        retry = recovered["pending"][0]
        self.assertEqual((retry["module"], retry["attempt"]), ("local", 2))
        old = pending[0]
        with self.assertRaisesRegex(ValueError, "does not match"):
            self.store.append(unique_event("interrupted", "late", effect=old, reason="Late old attempt"))

    def test_process_dies_after_terminal_seal_and_before_commit(self):
        self.admit()
        effect = self.store.pending()[0]
        pid = os.fork()
        if pid == 0:
            record = self.store._record

            def interrupted(database, seq, head, event):
                if event["data"]["kind"] == "completed":
                    os._exit(72)
                record(database, seq, head, event)

            self.store._record = interrupted
            self.submit(effect)
            os._exit(2)
        self.assertEqual(os.waitstatus_to_exitcode(os.waitpid(pid, 0)[1]), 72)
        self.assertEqual(len(self.store.snapshot()["running"]), 1)
        snapshot = Store(self.path, BINARY).recover()
        self.assertEqual(len(snapshot["running"]), 0)
        self.assertEqual(snapshot["pending"][0]["role"], "verify")
        self.assertEqual(snapshot["pending"][0]["attempt"], 1)

    def test_process_dies_after_callback_and_before_terminal_seal(self):
        self.admit()
        effect = self.store.pending()[0]
        payload = {"status": "delivered", "output_sha256": self.store.put(b"sealed-proposal-bytes")}
        pid = os.fork()
        if pid == 0:
            self.store.put = lambda _: os._exit(73)
            self.store.run(effect["id"], lambda _: payload)
            os._exit(2)
        self.assertEqual(os.waitstatus_to_exitcode(os.waitpid(pid, 0)[1]), 73)
        running = Store(self.path, BINARY).recover()["running"]
        self.assertEqual(running, [effect])
        resumed = self.store.recover(confirmed_stopped=True)["pending"]
        self.assertEqual(len(resumed), 1)
        self.assertEqual(resumed[0]["attempt"], 2)

    def test_callback_does_not_hold_database_writer_and_claim_is_exclusive(self):
        self.admit()
        effect = self.store.pending()[0]

        def callback(_):
            observer = Store(self.path, BINARY)
            self.assertEqual(observer.snapshot()["running"], [effect])
            with self.assertRaises(BlockingIOError):
                observer.run(effect["id"], lambda _: self.fail("same effect ran twice"))
            self.assertEqual(observer.admit("second", "rust", self.observation,
                                           ["primary"], "native-verifier"), "appended")
            return {"status": "delivered", "output_sha256": self.store.put(b"candidate")}

        self.store.run(effect["id"], callback)
        snapshot = self.store.snapshot()
        self.assertEqual(snapshot["seq"], 4)
        self.assertEqual(len(snapshot["pending"]), 2)

    def test_missing_or_corrupt_objects_and_tampered_events_fail(self):
        self.admit()
        effect = self.store.pending()[0]
        self.submit(effect)
        resource = self.store.put(b"candidate")
        (self.store.objects / resource).unlink()
        with self.assertRaises(FileNotFoundError):
            self.store.snapshot()
        self.assertEqual(self.store.snapshot(at=1)["seq"], 1)
        self.store.put(b"candidate")
        with sqlite3.connect(self.store.database) as database:
            database.execute("UPDATE events SET chain=? WHERE seq=2", ("0" * 64,))
        with self.assertRaisesRegex(ValueError, "chain mismatch"):
            self.store.snapshot()


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=Path)
    BINARY = parser.parse_args().binary
    unittest.main(argv=[__file__])
