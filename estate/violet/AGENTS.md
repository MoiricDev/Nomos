# Working on Violet

Use Jujutsu (`jj`) in this colocated Git checkout (public remote `kmosoti/violet`). Keep fixture, candidate, and evidence changes identifiable under a named study bookmark, starting from `jj status` and the [study ledger](workflow/ledger.json).

## Authority, Team & Custody

- **Provenance:** Record immutable Git commit IDs and input hashes in every receipt; keep hidden keys, model weights, and raw campaign data on local disk.
- **Role Discipline & Explicit Selectors:** Reserve `GPT-6.2 Astra` (**`xhigh`**) sparingly for genuinely uncertain architectural, algorithmic, or optimization decisions (specify the decision, competing explanations, exact evidence, constraints, deliverable, and settling test). `GPT-6.2 Sol` (**`high`**) leads execution and the worker queue; `GPT-6 Luna` owns public specs/fixtures; `GPT-6.1 Terra` owns independent holdout custody, scoring, and replay. Isolate concurrent writers in separate JJ workspaces and never let provider assistance bleed into offline candidate measurements ([Team and handoff](workflow/README.md)).

## Implementation & Compute Envelopes

- **Pure Rust `1.100.1`, Edition 2024:** Enforce `#![forbid(unsafe_code)]`, `<= 350` LOC per `.rs` file (`cargo +1.100.1 run --locked --offline -p xtask -- verify-boundaries`), and zero Python research code.
- **Google Colab Training:** Use full Colab GPU/TPU resources via the `colab-operator` skill (`0 CU` local rootless `youki` cross-builds, keyring-only secrets, zero `dev`/`confirm` holdout uploads, verified `Active assignments: 0` teardown).
- **Local `fedora-blade` Evaluation:** Reserve `fedora-blade` (`16 GB` RAM, `0 B` swap, `3,584 MiB` kernel `dmem` cap, `0 B` retained VRAM, current-boot `X-00` gate) for on-device workloads and scored offline evaluations with frozen candidate outputs before independent grading ([Workstation procedures](research/workstation.md) · [Local benchmarks](experiments/local-benchmarks/)).

## Sealing, KB & Reporting

- **Skills & Swarm Execution:** Follow `.agents/skills/violet-research-workflow/SKILL.md` (and global `jj-swarm-ops`) for JJ swarm isolation, `0 CU` pre-flight gates, and KB/Atlas sealing.
- **Evidence & Rebuilds:** Keep the Drive snapshot reproducible, preserve failures, update `workflow/ledger.json`, verify SQLite KB (`workflow/run-cpu -- python3 -B knowledge/build.py --check`), and rebuild `/data/violet/atlas/index.html` strictly with pure-Rust `cargo +1.100.1 run --locked --offline -p xtask -- atlas` (never overwrite with legacy `workflow/kb atlas`).
- **Communication & Upstream Issues:** Lead research summaries with plain-English takeaways before metrics/provenance links; report terminal attempts via `workflow/report-run`; file needed FabricO11y changes as a sanitized issue + issue-numbered bookmark against `develop` ([Reporting procedure](workflow/README.md#fabrico11y-reporting)).
