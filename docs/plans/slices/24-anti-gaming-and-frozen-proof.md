# Slice 24: Anti-Gaming Verification Flow, Frozen-Proof Skill, and Grounded Rust/Nix MCP Tooling

## Goal

Close the five specification-gaming vectors identified after Wave 7 (`ADR 0033`). Anchor every active capability in `docs/architecture/capabilities.toml` to active `SM-*` semantic mutants, enforce static test hygiene (`check-test-hygiene`), and run in-tree fuzzing (`fuzz`) with `cover` milestones and `stats_alloc` allocation ceilings alongside diff-scoped mutation checking (`mutants diff`) and unified slice verification (`verify-slice`). Pair the verification gates with locked `Cargo.lock` and `nixos-26.11` `flake.lock` introspection (`cargo xtask lookup`, `cargo xtask mcp`, `.mcp.json`, `.nixd.json`, `flake.nix`) and enforce `.agents/skills/frozen-proof/SKILL.md` across `AGENTS.md`, `CONTRIBUTING.md`, pull-request templates, and CI.

## Layers

| Layer | Module | Change |
| --- | --- | --- |
| Core (`crates/core/`) | untouched | untouched |
| Port (`crates/ports/`) | untouched | untouched |
| App (`crates/app/`) | untouched | untouched |
| Adapter (`crates/adapters/`) | untouched | untouched |
| Bin / Verifier (`crates/bin/nomos-xtask/`) | `capabilities`, `change_template`, `hygiene`, `fuzz`, `mutants_diff`, `tooling_mcp`, `verify_slice` | Enforce `SM-*` anchors, PR `Anti-Gaming and Frozen Proof` section, static test hygiene, in-tree `cover` + `stats_alloc` fuzzing, diff-scoped mutation checking, and locked Rust/Nix CLI + stdio MCP grounding |
| Nix (`flake.nix`, `.nixd.json`) | `devShells` | Add `rust-analyzer` and `nixd` plus `.nixd.json` pinned to `nixos-26.11` options |

## Reuses

- `nomos-core` (`machine`, `time`, `lease`, `offload`, `retry`, `id`, `mesh`, `nix`) as pure Sans-I/O subjects under `fuzz` and `SM-*` semantic mutants.
- `nomos-xtask::trust` (`classify_paths`, `check`) as the single owner of `verification/trust-boundary.toml` classification.
- `stats_alloc` from `[workspace.dependencies]` for exact per-input heap-allocation metering.

## Owns

- Static anti-gaming test hygiene (`nomos-xtask::hygiene`), in-tree non-vacuous fuzzing (`nomos-xtask::fuzz`), diff-scoped boundary/logic mutation checking (`nomos-xtask::mutants_diff`), unified slice verification (`nomos-xtask::verify_slice`), and locked Rust/Nix stdio MCP grounding (`nomos-xtask::tooling_mcp`).
- Protected Frozen-Proof agent runbook (`.agents/skills/frozen-proof/SKILL.md` and `.claude/skills`).

## Oracle

- 12 new active semantic mutants (`SM-MACHINE-001`, `SM-CLOCK-001`, `SM-LEASE-001`, `SM-OFFLOAD-001`, `SM-OFFLOAD-002`, `SM-RETRY-001`, `SM-REQID-001`, `SM-MESH-001`, `SM-NIX-001`, `SM-NIX-002`, `SM-SQLITE-001`, `SM-NAR-001`) all verified `caught` by their named evidence-bearing tests.
- Unit negative controls for `[capability-unanchored-by-mutant]`, `[forbidden-score-target]`, `[trust-unclassified-member]`, `[test-vacuous-assertion]`, `[test-discarded-decision]`, `[fuzz-cover-unreached]`, delta-debugging payload shrinking, diff-mutant parsing/ledger validation, and stdio MCP JSON-RPC `initialize` / `tools/list` / `tools/call`.

## Complexity

| Function | Time | Aux space | Hot path | Evidence owed |
| --- | --- | --- | --- | --- |
| `hygiene::check` | $O(\lvert F \rvert + B_{\text{test}})$ in test file count $\lvert F \rvert$ and source bytes $B_{\text{test}}$ | $O(B_{\max})$ per inspected test file | no | line-scan bound over workspace test files |
| `fuzz::run` | $O(\lvert T \rvert \cdot (S + K) \cdot b)$ across targets $\lvert T \rvert$, seeds $S$, mutations $K$, and input bytes $b \le 512$ | $O(b + \lvert M \rvert)$ in input bytes $b$ and cover milestones $\lvert M \rvert$ | yes | `stats_alloc` per-input linear ceiling $c_1 \cdot b + c_0$ enforced on every execution |
| `mutants_diff::run` | $O(B_{\text{diff}} + L \cdot T_{\text{pkg}})$ for diff bytes $B_{\text{diff}}$ and $L \le \text{limit}$ evaluated crate test runs | $O(B_{\text{file}} + L)$ | no | bounded candidate cap `DEFAULT_DIFF_LIMIT` (`64`) |
| `tooling_mcp::lookup_crate_api` | $O(\lvert P \rvert + B_{\text{src}})$ over resolved packages $\lvert P \rvert$ and target crate source bytes $B_{\text{src}}$ | $O(I_{\max})$ capped at $120$ returned signatures | no | single `cargo metadata --locked` subprocess + bounded scan |

## ADRs and Trust-Boundary Commits

- [ADR 0033](../../adr/0033-anti-gaming-verification-and-frozen-proof.md) (`Trust-Boundary: specification`) + `docs/architecture/capabilities.toml` `semantic_mutants` anchors and regenerated `docs/formal/oracle-map.md`.
- Verifier commits (`Trust-Boundary: verifier`): 12 `SM-*` patches and `verification/evidence-oracles.toml` pins; `nomos-xtask` anti-gaming/fuzz/MCP modules and `verification/fuzz/` + `verification/equivalent-mutants.toml`; `.agents/skills/frozen-proof/SKILL.md`, `.claude/skills`, `.mcp.json`, `verification/trust-boundary.toml`, `.github/CODEOWNERS`, `.github/PULL_REQUEST_TEMPLATE.md`, `.github/ISSUE_TEMPLATE/slice.yml`, `verification/checks.toml`, and `.github/workflows/ci.yml`.

## Deletes

None (pure additive verification, skill, and grounding gates).

## Depends On

Slices S00–S23.

## Unchecked

- Full syntactic mutation sweeps over unchanged files remain on the weekly scheduled `ci/mutation` workflow; `mutants diff` evaluates changed `[implementation]` lines up to `--limit` (`64` by default in PR CI, unbounded with `--limit 0`).
- Coverage-guided LLVM `libFuzzer` with sanitizers remains optional external exploration; `cargo xtask fuzz` runs deterministically on pinned stable Rust `1.100.1`.
