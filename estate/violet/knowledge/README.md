# Violet knowledge base

Independent offline replay matched both references and rejected both negative controls for the public graph and Rust fixtures. The active local registry includes six candidate study cards, the replay milestone and engineering transfer. The transition-world benchmark previously replayed 6,548 traces with balanced public capacities across training, tuning and matched holdout. Harness² and symbolic GraphRAG synthetic qualification scored 24/24 in both retrieval arms. Its exploratory model comparison reached 2/2 in each arm at unequal realized token costs. [Independent replay](../experiments/local-benchmarks/runs/terra-offline-v1/verification.md) · [Local benchmark dossier](../research/local-benchmarks/README.md) · [Current ledger](../workflow/ledger.json)

## What the evidence supports

| Question | Current reading | Consequence for Violet |
| --- | --- | --- |
| What does training on execution traces show? | CWM uses interpreter trajectories with a dense decoder-only model. The source motivates execution supervision. Model factorization is a separate choice. | X-02 fixes the exact transitions. X-03 and X-04 compare architectures on common semantics. [CWM, S-P01](https://arxiv.org/abs/2510.02387) |
| What makes a useful world model? | A study on three continuous-control environments found that one-step fidelity and planning success can diverge. Action-conditioned video planning provides a different domain of evidence. | Use held-out multi-step goal success, replay of proposed actions, and a matched recurrent or tabular control. [S-P05](https://arxiv.org/abs/2610.19375) · [S-P11](https://arxiv.org/abs/2506.09985) |
| Which decoder earns more compute? | Iterative denoising supports constraint feedback. Discrete flow matching offers a different refinement schedule. Laptop advantage remains an empirical question. | Compare with a deterministic fixer and tiny AR decoder on functional pass and time to a valid edit. Defer the hybrid until its parts earn their place. [S-P06](https://arxiv.org/abs/2605.16829) · [S-P07](https://arxiv.org/abs/2407.15595) |
| How should evidence change behavior? | Proofs carry properties, assumptions, versions and bounds. Incremental views depend on which events arrived. Replay may help learning under a specific regime. | X-09 keeps proof, test, refutation and unknown distinct. X-10 injects known omissions. X-11 simulates host actions. X-08 requires retention and reversible revisions. [S-P08](https://arxiv.org/abs/2605.03822) · [S-P10](https://arxiv.org/abs/2203.16684) · [S-P04](https://arxiv.org/abs/2609.36952) |
| When would retrieval or harness adaptation earn its cost? | Typed paths can answer dependency questions exactly. Harness² refines execution guidance around a frozen model. Their interaction on Violet remains open. | Score answers and supporting records together. Compare each mechanism alone and together against equally budgeted controls. [X-14 research card](../experiments/X-14/README.md) |
| What does the workstation policy permit? | One worker with a configured 16 GB aggregate host RAM ceiling, zero swap and unrestricted CPU bandwidth. The previous CUDA 13.5 matrix demonstrated a 1,792 MiB hard device memory cap. | The 4 GB VRAM profile requires current-boot qualification for its loaded configuration. [Policy](../workflow/policy.json) · [Previous GPU gate](../experiments/X-00/runs/fedora-r620-private-receipts-20261118/gate.json) |

## How the data was reconciled

1. **Identify the snapshot.** Match byte counts and SHA-256 digests for all six payloads in the Drive manifest. Record the manifest's own digest alongside the working inputs in `files`. The combined JSON carries the full graph and detail tables.
2. **Cross-check representations.** The JSONL node and edge records and GraphML properties agree with the combined JSON by ID. All eight workbook data tabs agree cell by cell with their corresponding fields, after normalizing numeric display and blanks. The Overview counts match. The 414 detail rows across those tabs include 151 nodes, 179 edges, 16 claim assessments, 14 experiments, 11 work packages, eight hardware entries, ten decisions and 25 source records. These are related projections of one import.
3. **Resolve meaning before retrieval.** Edge endpoints and source IDs resolve. Source nodes use the field named `source_ids` to store their own URL. For other records, the field holds citation IDs. The `citations` table normalizes the latter. For all 16 claims, the node proposition, verdict, assessment and linked sources agree with the claim table. Use `claim_register` to read the verdict and assessment alongside the proposition under review. For example, C-002's proposition claims that better one-step error guarantees better planning. Its imported verdict is **contradicted**.
4. **Sequence the studies.** Prerequisites in both the experiment and work-package tables agree with the Markdown cards and directed graph. Both dependency graphs are acyclic. `prerequisites` gives one-hop study links. `prerequisite_closure` also includes indirect requirements. Neither view claims a prerequisite passed.
5. **Add current evidence with provenance.** The working layer adds X-14 through X-22, dated source records and findings with explicit scope and limitations. It derives local prerequisite edges from registered cards and checks the complete study graph for unknown prerequisites and cycles. The literature review includes the primary abstracts of S-P01 through S-P12 and source records for the six local mechanisms. Imported repository descriptions retain their snapshot status. Cite a revision and inspect it before making current implementation claims. Of the 179 imported edges, 127 have no attached source ID. All 127 are labeled `proposed`. They can describe a design or prerequisite without establishing an empirical outcome. [Review records](review.json)

## Queries worth keeping

Open the SQLite prompt with `python3 -m sqlite3 knowledge/violet.sqlite3` and run these queries. IDs remain stable across the original plan, graph, workbook and database.

```sql
-- What can move forward, in which window, and what would settle it?
SELECT position, id, family, work_window, current_position, outcome, next_decision
FROM study_plan ORDER BY position;

-- What are the effective limits, and what evidence supports the current decision?
SELECT question, decision_gate, policy_revision, ram_bytes, vram_bytes, cpu_quota
FROM study_plan WHERE id='X-00';
SELECT path FROM study_evidence WHERE study='X-00' ORDER BY path;

-- Which studies does X-12 depend on, including through X-09?
SELECT prerequisite FROM prerequisite_closure
WHERE study = 'X-12' ORDER BY prerequisite;

-- What did we actually learn about the hard cap, and from where?
SELECT f.as_of, f.basis, f.statement, f.limitation, s.id, s.url
FROM finding_subjects a JOIN findings f ON f.id = a.finding_id
JOIN citations c ON c.record_id = f.id JOIN sources s ON s.id = c.source_id
WHERE a.subject_id = 'X-00' ORDER BY f.id, s.id;

-- Read the assessed claim, its disposition, and its citations together.
SELECT imported_verdict, assessment, source_ids, proposition_assessed
FROM claim_register WHERE id = 'C-002';

-- Full-text results include the evidence label and scope in their body.
SELECT id, kind, body FROM search
WHERE search MATCH 'worker AND supported' ORDER BY rank LIMIT 5;
```

The X-12 dependency query returns X-02 and X-09. For X-00, the sources distinguish NVIDIA's documented mechanism, the local readback failure, and the owner's sharing requirement. Use the original imported projection for X-14 retrieval comparisons and keep worked examples out of the held-out evaluation.

## Updating the index

Full-text findings carry their observation date, and imported graph entries identify the Drive snapshot. The active `study_plan` and study search records expose configured ceilings of 4 GB VRAM and 16 GB RAM. SQL NULL in `cpu_quota` means unlimited CPU bandwidth. For the original Drive assumptions, including its 4,096 MiB proposal, query `experiments` and `hardware`. For run evidence, join `study_evidence.path` to `files.path` to obtain the file hash and consult the receipt for the effective limits and qualification scope.

The index combines the seven-file snapshot with the [task ledger](../workflow/ledger.json), [policy revision](../workflow/policy.json), dated [review records](review.json), [host observation](workstation.json), study cards and the current plan. Preserve the imported snapshot as a versioned unit. The review also pins the digest of the local host receipt. Add later observations with their date, source, scope, subject and limitation. Update the current decision when the evidence changes. The database is a derived artifact. From the project directory:

```sh
./workflow/run-cpu -- python3 -B knowledge/build.py
./workflow/run-cpu -- python3 -B knowledge/build.py --check
```

The rebuild uses the Python standard library and SQLite FTS5. It runs offline, checks the inputs and publishes the database by atomic replacement. The check rebuilds the expected index in memory, verifies the existing database read-only, and compares the relational content and representative search results. Primary-paper readings establish what those authors report. Violet-specific performance, GPU enforcement and promotion require local experiment receipts.

## Decisions and observations

Findings hold dated observations, with a measurement basis, scope and
citations. Local decisions link to the findings that justify the choice.
They record an alternative and a condition for reconsideration. A new
decision can name the earlier ID in `supersedes`. Both remain available
in the index and `current_decisions` shows the active revision of each
decision chain. Study hypotheses and evaluation gates live in their
protocols. Study scheduling lives in the task ledger.

```sql
SELECT d.id, d.as_of, d.preferred, d.pivot_trigger,
       f.statement, f.limitation
FROM current_decisions d
JOIN decision_findings b ON b.decision_id = d.id
JOIN findings f ON f.id = b.finding_id
ORDER BY d.as_of, d.id, f.id;
```

## Epoch 2.1 Truth Maintenance & Curation

Versioned record shards under `knowledge/records/` (including `wave5_kb_curation.json`) implement non-destructive epistemic ablation:
- **Exact arbitrary-depth closure:** `schema.sql` computes `collapsed_records` via topological state-vector recursion over `effective_support_groups` (excluding `superseded_support_groups`), `curated_derived_records`, and induced ordinary `edges` endpoint closure, matching `crates/leonardo-verify/src/kb_ablation.rs` (`check_closure_parity` enforced by `build.py`).
- **Strata, overlays, and review:** `epistemic_strata` and `source_taxonomy` classify every record's epistemic role (`measured_finding`, `bounded_proof`, `negative_constraint`, `current_policy`, `open_hypothesis`, `design_vocabulary`, `risk`, `historical_observation`, etc.); `record_overlays` appends scoped interpretations to FTS search; `refined_records` separates non-contradictory `refines` links from `needs_review`.
- **Audits and Atlas builds:** Run `./workflow/run-queued -- cargo +1.100.1 run --locked --offline -p xtask -- kb-audit` (`--check`) to verify all six ablation experiments (`A..F`), and `./workflow/run-queued -- cargo +1.100.1 run --locked --offline -p xtask -- atlas` to rebuild `/data/violet/atlas/index.html`.

