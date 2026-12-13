# Study X-33 Results: KB Maturation & Zero-Loss Storage Lifecycle

## Verdict

All Study X-33 KB maturation and storage lifecycle checks **passed** inside bounded worker runs (`violet-research.service` via `workflow/run-queued`), while live Google Drive eviction stays **strictly fail-closed (0 B evicted)** because `moiric-google-drive:moiric-hub` currently returns `invalid_grant`.

## 1. Knowledge Base v2 Backfill & Integrity

- **Builder & Index Parity**: `knowledge/build.py --check` exited `0` (`Verified snapshot replicas, provenance, dependency graphs and the current SQLite index.`) via bounded worker receipt `/data/violet/x33-runs/kb-build-check.json` (`elapsed=0.264s`, `memory_peak_bytes=37863424`, `source_revision=9fcf0559905aeb1bc75643c8568672f6d7086dce`).
- **Backfill Coverage (`X-00..X-32`)**:
  - Records: `819` total (`807` live, `12` revoked, `12` collapsed; `0` orphans in bidirectional `EXCEPT` checks between `records` and `search`).
  - Quantitative & epistemic layer: `36` attempts, `75` metric cells, `37` analyses, `19` `epistemic_lineage` edges (`seq_order` `1..19`, including 2026-11-22 same-day chains for PushT geometry & X-32 claim support, plus X-06 `103,354` violations, X-08 `16.40`-pt forgetting & `60`/`600,000` rollback, X-13 weighted-phase `2/80`, X-15 `256/256` BFS vs `236/256` alternating, X-16 unary `103/128` + `640` excluded prototype roots, X-17 `0/192` JEPA near-miss, X-18 `10,8,10/144` diffusion vs `103/144` grammar, X-19 `26`-bit `720/720` vs `30`-bit `630/720`/`693/720`, X-29 LongMemEval `29,491–32,588 B` read confound & missing `question_date`, X-30 LeWM `C-002`, X-32 `2/24` local vs `17/24` Luna + `trusted_card_match` counterexample), `31` support groups, `7` baseline storage bundles.
  - Views: `4` `active_frontier` studies (`X-30`, `X-14`, `X-06`, `X-13`, all equi-joined cleanly to `fedora-shared-v3` with zero Cartesian cross-join multiplication), `8` `needs_review` items (`stale_or_contested`: `C-002`, `C-006`, `F-104`, `F-31`, `F-62`, `F-63`, `F-65`, `F-69`), `31` `dead_end_registry` entries with explicit `reopen_trigger` strings.
- **Standalone HTML Atlas**: Generated `/data/violet/atlas/index.html` (`523,543 B`, `sha256=538a2cc19451cb611f53a2f8c84c743ec96323a2e067a63946f046f6a10d1a6c`, stamped `git_sha=9fcf0559905aeb1bc75643c8568672f6d7086dce`).

## 2. Live `/data/violet` Inventory & Fail-Closed Remote Status

- **Ext4 Filesystem**: `/dev/mapper/data` mounted at `/data` (`ext4`) — `490,984,882,176 B` total, `346,988,343,296 B` used (`70.67%`), `138,979,934,208 B` (`129.44 GiB`) free.
- **Inode-Deduplicated Tree Walk (`./workflow/storage --root /data/violet --json inventory`)**:
  - `77,715` directories, `453,227` regular files traversed, `4,146` symlinks.
  - `409,870` unique inodes (`117,746` hardlinked inodes): `143,710,539,776 B` (`133.84 GiB`) deduplicated physical allocation vs `142,677,850,396 B` logical.
  - Cross-tree hardlink attribution confirmed `shared_hardlink_bytes` across `x29-runs` (`4,670,070,784 B`), `public-models` (`2,871,488,512 B`), `composite-v1` (`895,963,136 B`), and `kani-streak.soenNGR0` (`508,231,680 B` shared vs `32,768 B` exclusive).
  - Cargo `*/target/**/incremental` directories detected: `257,503,232 B` (`245.57 MiB`), including `/data/violet/x32-runs/trash/x32-video-method-checks-01/target/debug/incremental` (`110` files, `11,177,984 B`).
  - All `6/6` SHA-256 entries in `/data/violet/research-retention/tesseract-violet-cache-review-v1.json` verified intact on disk (`all_preserved_ok=true`, `errors=[]`).
- **Google Drive Probe (`./workflow/storage --json status`)**:
  - Exit code `1` within 10s probe bound: `error_kind="invalid_grant"`, `evict_allowed_global=false`, `reclaimable_now_bytes=0`.
  - Exact surfaced recovery command: `rclone config reconnect moiric-google-drive:`.

## 3. Automated Test Suite

`experiments/X-33/test_kb_and_storage.py` ran **9/9 tests passing (`OK`)** via `/home/kmosoti/Projects/labs/violet/workflow/run-queued` (`x33-tests.json`, `elapsed=4.316s`, `memory_peak_bytes=146096128`):
1. `test_01_strict_null_pk_and_enum_rejection`: `NULL` in any of the 7 `metric_cells` `WITHOUT ROWID` PK columns, duplicates, wrong `STRICT` types, and bogus enums all raise `sqlite3.IntegrityError`.
2. `test_02_multi_policy_study_plan_no_cross_join`: multi-policy `workflow/policy.json` produces exact `33` `study_plan` rows (never Cartesian `33 * N`), binds distinct `ram_bytes` per `policy_revision`, and rejects unknown revisions.
3. `test_03_same_day_seq_order_and_uniqueness`: validates 2026-11-22 monotonic causal `seq_order` ordering and rejects duplicate `seq_order`.
4. `test_04_diamond_support_group_partial_vs_total_withdrawal`: confirms `(PREM-A OR PREM-B)` diamond `CLAIM-V` + downstream `CLAIM-W` remain live (`surviving_alternate`) when `PREM-A` is invalidated (while single-path `CLAIM-Z` collapses), then both collapse cleanly (`collapsed_support`) upon `PREM-B` falsification.
5. `test_05_atlas_html_escaping_xss_and_git_stamp`: confirms `<script>`, `<img>`, `&`, `'`, `"` and `</script>` payloads are escaped cleanly in both HTML header attributes and JSON script payload.
6. `test_06_include_superseded_and_atomic_amend_supersede_and_dag_checks`: verifies active-only default vs `--include-superseded`, bidirectional `EXCEPT` parity, atomic shard+manifest+DB `supersede`, and cycle rejection with full file rollback.
7. `test_07_inventory_hardlinks_and_incremental_detection`: verifies `exclusive_bytes` vs `shared_hardlink_bytes` across hardlinked trees and incremental dir detection.
8. `test_08_full_local_rclone_seal_offload_evict_hydrate_and_drift_guard`: verifies real `rclone` `seal -> offload -> evict -> hydrate`, pre-offload eviction refusal (`0 B`), corrupted remote refusal (`0 B`), and post-seal source drift refusal (`0 B`).
9. `test_09_fail_closed_invalid_grant_and_custody_blocks`: verifies `status` surfaces `invalid_grant` + `rclone config reconnect moiric-google-drive:`, `evict` deletes **`0 B`** under `invalid_grant` even for previously `offloaded_verified` bundles, and `local_custody_restricted` refuses remote offload.
