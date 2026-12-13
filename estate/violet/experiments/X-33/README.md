# Study X-33: Knowledge Base Maturation & Zero-Loss 3-Tier Storage

## Objective

Promote Violet's research knowledge base (`knowledge/`) and local/remote storage lifecycle (`workflow/storage`) to deterministic, fail-closed, audit-ready Epoch 2 infrastructure while maintaining 100% backward compatibility with Epoch 1 records and `knowledge/build.py --check`.

Note: Formal Lean 4.24.0 proofs for the foundational invariants live separately under [`experiments/X-33/formal/`](formal/README.md).

## Scope & Owned Artifacts

1. **Knowledge Schema & Deterministic Builder**
   - [`knowledge/schema.sql`](../../knowledge/schema.sql): fixes the `study_plan CROSS JOIN resource_policy` bug via `queue.policy_revision` equi-join; introduces SQLite `3.51.2` `STRICT` v2 tables (`attempts`, `metric_cells` `WITHOUT ROWID` with 7 `NOT NULL` PK columns, `analyses`, `epistemic_lineage` with `seq_order UNIQUE`, `support_groups`, `support_group_members` `WITHOUT ROWID`, `storage_bundles`) and views (`revoked_records`, `collapsed_records`, `live_records`, `needs_review`, `dead_end_registry`, `active_frontier`).
   - [`knowledge/build.py`](../../knowledge/build.py): ingests [`knowledge/records/manifest.json`](../../knowledge/records/manifest.json), verifies SHA-256 and byte sizes per shard, enforces duplicate-ID rejection and DAG acyclicity across supersession/invalidation/falsification and support edges, indexes analyses/lineage into `search` FTS5, and validates both count parity and bidirectional `EXCEPT` parity (`records EXCEPT search` and `search EXCEPT records`) in `populate()` and `compare()`.

2. **Epoch 1 Structured Backfill (`X-00..X-32`)**
   - [`knowledge/records/epoch1_backfill.json`](../../knowledge/records/epoch1_backfill.json) & [`knowledge/records/manifest.json`](../../knowledge/records/manifest.json): 36 attempts, 75 metric cells, 37 analyses, 19 `epistemic_lineage` edges, 31 support groups, and 7 baseline storage bundle records, plus rebuilt [`knowledge/violet.sqlite3`](../../knowledge/violet.sqlite3).

3. **Knowledge CLI & Standalone Atlas**
   - [`workflow/kb`](../../workflow/kb) (`0755`, Python 3 stdlib): `brief`, `search [--include-superseded]` (active-only default), `compare`, `why <id>`, `stale`, `dead-ends`, `amend`/`supersede` (transactional shard/manifest/DB rebuild + post-amendment stale report + cycle rollback), and `atlas` (standalone HTML generated at `/data/violet/atlas/index.html` with `html.escape`, script-JSON escaping, and `textContent` rendering).

4. **Zero-Loss 3-Tier Storage CLI**
   - [`workflow/storage`](../../workflow/storage) (`0755`, Python 3 stdlib): inode-deduplicated `inventory` (separating `exclusive_bytes` vs `shared_hardlink_bytes`, detecting `*/target/**/incremental` caches, verifying retention receipt hashes), `status` (`findmnt`/ext4 probe + 10s-bounded `rclone lsd`), `seal` (sorted `tar` + `zstd` + SHA-256 + extract verification), `offload` (`rclone copyto --immutable --checksum` + `rclone check --one-way` + remote object uniqueness check + fresh restore round-trip `sha256sum --check`), fail-closed `evict` (0 B deleted if remote unverified, corrupted, drifted, restricted, or `invalid_grant`), and `hydrate`.

5. **Verification Suite**
   - [`test_kb_and_storage.py`](test_kb_and_storage.py): 9 automated unit/integration tests covering all 6 KB behavioral requirements plus storage inventory hardlink accounting, real local-remote `rclone` lifecycle (`seal -> offload -> evict -> hydrate`), source-drift/corruption guards, and fail-closed `invalid_grant` 0-B eviction enforcement.

## Commands

```bash
python3 -B knowledge/build.py --check
python3 -B -m unittest -v experiments/X-33/test_kb_and_storage.py
./workflow/kb atlas
./workflow/kb brief
./workflow/kb stale
./workflow/kb dead-ends
./workflow/storage --root /data/violet --json inventory
./workflow/storage --json status
```
