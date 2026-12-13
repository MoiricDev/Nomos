"""Run narrow LongMemEval native-data baselines over sealed public projections."""

from argparse import ArgumentParser
from dataclasses import dataclass
from functools import partial
from hashlib import sha256
import json
import os
from pathlib import Path
import selectors
import subprocess
from time import monotonic

from probe import HERE, ROOT, offline, packed

STATE_LIMIT = 32 * 1024
REQUEST_LIMIT = 32 * 1024
ANSWER_LIMIT = 8 * 1024
INLINE_STATE_LIMIT = 4 * 1024
DEVELOPMENT_ADMISSION_SHA256 = "a11c7a92c4c9f33234d5388c9aa96db9d5a28beeefe96dc59178a40a342b89bc"
INLINE_DEVELOPMENT_ROOTS = (("root-000", 23), ("root-001", 21))


@dataclass
class Peer:
    process: subprocess.Popen
    request_bytes: int = 0
    response_bytes: int = 0

    def exchange(self, request, *, administration=False, snapshot=False):
        wire = packed(request) + b"\n"
        if not administration and len(wire) > REQUEST_LIMIT:
            raise ValueError("candidate request exceeds the public boundary")
        self.process.stdin.write(wire)
        self.process.stdin.flush()
        limit = STATE_LIMIT + 128 if snapshot else ANSWER_LIMIT
        deadline = monotonic() + 120
        with selectors.DefaultSelector() as poller:
            poller.register(self.process.stdout, selectors.EVENT_READ)
            data = bytearray()
            while not data.endswith(b"\n"):
                remaining = deadline - monotonic()
                if remaining <= 0 or not poller.select(timeout=remaining):
                    raise TimeoutError("candidate did not finish its JSONL reply")
                chunk = os.read(self.process.stdout.fileno(), min(4096, limit + 1 - len(data)))
                if not chunk:
                    raise EOFError("candidate closed its JSONL output")
                data += chunk
                if len(data) > limit or data.count(b"\n") > 1:
                    raise ValueError("candidate answer exceeds the protocol frame")
        self.request_bytes = len(wire)
        self.response_bytes = len(data)
        return json.loads(data)


def run_session(binary, policy, callback, additional_args=()):
    command = offline.sandbox_argv(
        ["/candidate/program", policy, *additional_args], [(binary, "/candidate/program")]
    )
    with subprocess.Popen(
        command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, env={},
        preexec_fn=partial(offline.limits, False),
    ) as proc:
        try:
            answer = callback(Peer(proc))
            proc.stdin.close()
            if proc.wait(timeout=2):
                raise RuntimeError("candidate did not exit cleanly")
            return answer
        finally:
            if proc.poll() is None:
                proc.kill()


def execute(binary, policy, root, representation, state_cap, expected_pages=None, account=False):
    page_paths = sorted((root / representation).glob("page-*.json"))
    if not page_paths:
        raise ValueError("no public pages for the requested projection")
    if expected_pages is not None and len(page_paths) != expected_pages:
        raise ValueError("public page count changed from the inline-state preregistration")
    page_hashes = [sha256(path.read_bytes()).hexdigest() for path in page_paths]
    executable_args = ("inline-state-4096",) if state_cap == INLINE_STATE_LIMIT else ()

    def ingest(peer):
        receipts = []
        for page, path in enumerate(page_paths):
            entries = json.loads(path.read_bytes())
            response = peer.exchange({"op": "ingest", "page": page, "records": entries})
            if response.get("status") != "ingested":
                raise ValueError("candidate failed a public page update")
            if account:
                response.update(request_bytes=peer.request_bytes, response_bytes=peer.response_bytes)
            receipts.append(response)
        saved = peer.exchange({"op": "snapshot"}, administration=True, snapshot=True)["state"]
        if len(packed(saved)) > state_cap:
            raise ValueError("persisted state violates the frozen byte cap")
        return receipts, saved

    per_page, state = run_session(binary, policy, ingest, additional_args=executable_args)
    question = json.loads((root / "query.json").read_bytes())
    if set(question) != {"question"}:
        raise ValueError("query projection includes fields other than the public question")

    def query(peer):
        restored = peer.exchange({"op": "restore", "state": state}, administration=True)
        if restored.get("status") != "restored":
            raise ValueError("candidate failed to reopen its saved state")
        reopened = peer.exchange({"op": "snapshot"}, administration=True, snapshot=True)["state"]
        if packed(reopened) != packed(state):
            raise ValueError("candidate restart changed its serialized state")
        answer = peer.exchange({"op": "query", **question})
        return answer, peer.request_bytes, peer.response_bytes

    answer, query_bytes, answer_bytes = run_session(binary, policy, query, additional_args=executable_args)
    bytes_on_disk = len(packed(state))
    row = {
        "root": root.name,
        "policy": policy,
        "representation": representation,
        "projection_sha256": page_hashes,
        "query_sha256": sha256(packed(question)).hexdigest(),
        "ingestion": per_page,
        "serialized_state_sha256": sha256(packed(state)).hexdigest(),
        "serialized_state_bytes": bytes_on_disk,
        "result": answer,
    }
    if account:
        # The fixed local answer process receives the entire saved capsule at
        # restore. Its fallback ranks over this retained array in-process.
        searched = None if "grounded_slot" in answer else len(packed(state["turns"]))
        row["read_write_accounting"] = {
            "serialized_state_write_bytes": bytes_on_disk,
            "serialized_state_restore_read_bytes": bytes_on_disk,
            "retained_journal_rank_scan_serialized_bytes": searched,
            "visible_state_read_cap_bytes": INLINE_STATE_LIMIT,
            "entire_restored_state_within_visible_cap": bytes_on_disk <= INLINE_STATE_LIMIT,
            "query_request_wire_bytes": query_bytes,
            "delivered_answer_wire_bytes": answer_bytes,
            "delivered_hypothesis_json_bytes": len(packed(answer["hypothesis"])),
        }
    return row


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("revision")
    parser.add_argument("binary", type=Path)
    parser.add_argument("projection", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--grounded", action="store_true")
    parser.add_argument("--inline-development", action="store_true")
    args = parser.parse_args()
    for source in (Path(__file__), HERE / "src/bin/longmem-policy.rs", HERE / "src/lib.rs", HERE / "Cargo.lock", HERE / "probe.py", ROOT / "experiments/local-benchmarks/run.py"):
        pinned = subprocess.check_output(
            ["git", "-C", str(ROOT), "show", f"{args.revision}:{source.relative_to(ROOT)}"]
        )
        if pinned != source.read_bytes():
            raise ValueError(f"execution input differs from the frozen source: {source}")
    roots = sorted(args.projection.glob("root-*"))
    state_cap = STATE_LIMIT
    required_pages = {}
    if args.inline_development:
        manifest = (args.projection / "admission.json").read_bytes()
        if not args.grounded or sha256(manifest).hexdigest() != DEVELOPMENT_ADMISSION_SHA256:
            raise ValueError("inline development requires the frozen grounded development cohort")
        required_pages = dict(INLINE_DEVELOPMENT_ROOTS)
        roots = [args.projection / root for root in required_pages]
        state_cap = INLINE_STATE_LIMIT
    if not roots:
        raise ValueError("no projected roots")
    args.output.mkdir(mode=0o700)
    results = args.output / "predictions.jsonl"
    arms = (
        (("flat", "flat-off"), ("flat", "flat-on"), ("structured", "structured-off"),
         ("structured", "structured-on"), ("flat", "guarded-timestamp"))
        if args.grounded else (
            ("flat", "recent"), ("flat", "lexical"), ("structured", "recent"), ("structured", "lexical")
        )
    )
    with results.open("xb") as stream:
        for index, root in enumerate(roots):
            for representation, policy in reversed(arms) if index % 2 else arms:
                row = execute(args.binary.resolve(), policy, root, representation, state_cap,
                              expected_pages=required_pages.get(root.name))
                stream.write(packed(row) + b"\n")
                stream.flush()
    results.chmod(0o400)
    offline.write_new(args.output / "receipt.json", packed({
        "candidate_revision": args.revision,
        "binary_sha256": sha256(args.binary.read_bytes()).hexdigest(),
        "prediction_sha256": sha256(results.read_bytes()).hexdigest(),
        "arms": arms,
        "effective_durable_state_limit_bytes": state_cap,
        "roots": [root.name for root in roots],
    }) + b"\n")


if __name__ == "__main__":
    main()
