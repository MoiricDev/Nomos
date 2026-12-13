# 04 — Pure Rust Cockpit UI (`crates/iso-diagram` & `crates/infra-ui`: Typed Rust eDSL, 2.5D Hardware Sprites, Steam-Inspired Panels & 3-Gate Verification)

- **Jujutsu Change IDs:** `wypnszns` (initial Launcher × Obsidian × Hallmark cockpit) → `vvttovwt` (`crates/iso-diagram` strongly typed Rust eDSL & 12 procedural 2.5D hardware sprites, Steam-inspired desktop panels/options, `--simulate`, `--scene`, Warm Paper default, native Markdown runbooks, 3-Gate `iced_test`/`iced-mcp` workflow, and [`crates/fabric-telemetry`](../../crates/fabric-telemetry/) FabricO11y integration)
- **Crates & Entry Points:** [`crates/iso-diagram/`](../../crates/iso-diagram/), [`crates/fabric-telemetry/`](../../crates/fabric-telemetry/), [`crates/infra-ui/`](../../crates/infra-ui/), [`.mcp.json`](../../.mcp.json), [`crates/infra-ui/flows/`](../../crates/infra-ui/flows/)

---

## 1. Design Philosophy: Steam-Inspired Panels × Warm Paper Hallmark

`crates/infra-ui` is a pure-Rust ephemeral desktop cockpit built with `iced 0.14.0` (`wgpu` + `tiny-skia` software fallback for Wayland/headless reliability):

- **Canvas-First Cockpit Spatial Discipline:**
  - **Unified Top Cockpit Bar & Slim Footer (`view_chrome.rs`):** Places `1 Graph | 2 Overview | 3 Runbook & Spec | 4 Logs` navigation directly into a single `40px` top strip alongside `/ Ctrl+K` command search, cluster health, `Mode`, `Theme`, and `Inspector` toggles; bottom strip tracks live convergence / deployment asset counts and quick `Rust DSL` export.
  - **Deployment-Agnostic Mission Rail (`view_sidebar.rs`, `196px`):** Switches cleanly between single-cloud (`moiric · CLOUD`), live host (`live-host · FABRIC`), bare-metal/no-cloud (`homelab-ha · LOCAL`), multi-cloud/edge (`payment-gw · MULTI`), and blueprint (`asset-kit · KIT`) environments above a dynamic **`SERVICES`** navigator (`Overview`, `Control Plane`, `FabricO11y`, `Agent`, `WireGuard`, `Spot CI`, `VCS & Drive`, `Storage & Mem`) and filtered `ASSETS` list.
  - **Single Sleek Action Ribbon (`view.rs`, `44px`):** Combines primary `Pause`/`Play` or `Reconcile` CTA, selected target health, inline Sim step/drift/fault controls, `Diff`/`Probe Live IPv6`, and `View: Iso` / `View: 2D` in one strip so the 2.5D canvas receives maximum viewport height.
  - **Framed Card Inspector (`view_inspector.rs`, `224px`, `Ctrl+I`):** Card-grouped `SELECTED` telemetry, `SIGNAL FLOW` (`INBOUND`/`OUTBOUND` jumps), and `ACTIVITY` feed.
  - **Icon-First 2.5D Hierarchy (`view_graph_iso.rs`, `view_graph_iso_draw.rs`):** Scales all 12 hardware sprites to hero proportions (`1.48x`), reserving full two-line dotted-stem callout cards and pipe badges for the focused asset while keeping neighbor labels as whisper-light translucent base micro-tags.
- **Keyboard-First Navigation:** Modal `Ctrl+K` / `Ctrl+P` / `/` fuzzy Command Palette backed by `nucleo-matcher`, `j`/`k`/arrow target stepping, `1`–`4` tabs, `v` (`View: Iso` / `View: 2D`), `t` (`Theme: Paper` / `Theme: Slate`), and a deterministic `Esc` cascade (`palette -> confirm -> group filter -> exit`).
- **Astigmatism-Safe Warm Paper Default (`ThemeMode::WarmPaper`):** Defaults to warm archival paper (`#F6F2EA` canvas, `#EDE7DC` rail, `#1F1D1A` primary ink achieving `>= 7.0:1` WCAG AAA contrast) to avoid dark-mode halation blur, with instant `Theme: Slate` (`ObsidianSlate`) switching.
- **Hallmark Anti-Slop & Honest Metrics:** Zero raw `Color::from_rgb*`, gradients, drop-shadow blurs, or italic headings in any view or adapter module. Unmeasured `latency_ms`, `last_apply_ms`, and `drift_count` stay `Option<_>` and render strictly as `—` (never fabricated).

---

## 2. Strongly Typed `crates/iso-diagram` eDSL & Dual-Projection Canvas

[`crates/iso-diagram/`](../../crates/iso-diagram/) is a standalone zero-dependency (`#![forbid(unsafe_code)]`) diagramming engine shared between live simulation graphs, showcase scenes, and static SVG export:

- **Compile-Time Checked Rust Macro & Builders (`dsl.rs`, `model.rs`, `builder.rs`):** Authors write diagrams using either `iso_diagram! { ... }` (which binds `NodeId` variables at compile time for zones, nested subzones, and `edges { a -> b; a ~> (b, c); a ..> d; }`) or fluent `DiagramBuilder`/`ZoneBuilder` APIs, and can serialize any live cluster topology back into Rust code via `emit_rust_dsl(&Diagram)`.
- **Procedural 2.5D Hardware Asset Library (`assets/`):** 12 vector sprite generators emitting backend-agnostic `DrawPrim` primitives shaded via locked `MaterialTokens::resolve_tone`: `Rack { blades, pedestal }`, `Drum { rings }`, `Crate`, `Firewall`, `Switch { ports }`, `Router`, `Laptop`, `Lock`, `Chip`, `Cloud`, `Pod`, and `Balancer`.
- **Automatic Compaction, Nested Zones & Orthogonal Routing (`layout.rs`, `layout_tiers.rs`, `routing.rs`, `projection.rs`):** Zero hardcoded coordinates. Packs nested subzones and topological tiers left-to-right across isometric diamond grid mats (`Solid`, `Dashed`, `Wireframe`), routes obstacle-avoiding orthogonal Manhattan channels (`(du == 0) ^ (dv == 0)`) with midpoint chevrons and pipe badges, extrudes sprites back-to-front over an edge-to-edge diamond grid, hit-tests front-to-back, and de-overlaps two-line dotted-stem callout cards against zone titles and pipe badges.
- **Standalone SVG CLI (`iso-render`) & Cockpit Integration (`scene_adapter.rs`):**
  ```sh
  cargo run -p iso-diagram --bin iso-render -- --scene homelab-ha out.svg
  cargo run -p infra-ui -- --scene homelab-ha   # or payment-gateway | asset-gallery
  ```
  Switching `--scene` (`CLUSTER | HOMELAB | PAYMENTS | ASSETS` or Command Palette) works via bidirectional `snapshot_to_diagram` and `diagram_to_snapshot` adapters, while `v` still toggles between 2.5D Isometric and 2D Orthogonal schematic (`graph_layout.rs`, `view_graph_overlays.rs`).

---

## 3. Local Pre-Cloud Verification (`--simulate`) & NixOS VM Complement

Operators can verify cluster behavior locally without cloud spend:

```sh
cargo run -p infra-ui --target-dir target -- --simulate
```

1. **Animated 24-Node `ReconcilerCore` FSM (`simulator.rs`):** Steps the deterministic `petgraph` reconciler (`Runnable -> InFlight -> Converged`, `Backoff`, `Suspect` zombie inspection, `Poisoned`) with live playback (`Pause`/`Play`), single `Step`, cascading Merkle-DAG `Drift` injection, and `Fault / Zombie` recovery injection.
2. **Live IPv6 `[::1]` Daemon & `/usr/bin/bwrap` Probe (`sim_live.rs`):** Lazily boots in-process loopback `node-ctrl` (with temporary `$CREDENTIALS_DIRECTORY/llm-api-key`), `node-vcs` (`PackedDriveStore`), and mock Drive API servers, executes `agent-harness` inside `/usr/bin/bwrap`, verifies `HTTP 401` on lease expiration and `drive_list_calls == 0`, and records real measured `rtt_ms`.
3. **NixOS Full-Kernel Pre-Cloud Complement:** Before provisioning GCP VMs, validate WireGuard `wg0`, `systemd` `LoadCredential=`, and NFTables IPv6 rules with `nix build .#nixosConfigurations.node-ctrl.config.system.build.vm` and `nix flake check`.

---

## 4. Native Markdown Runbooks (`PaperMarkdownViewer`)

Tab 3 (`3  Runbook & Spec`) renders local Markdown notes natively via `iced::widget::markdown::view_with` (`view_tabs.rs`), overriding code blocks in `PaperMarkdownViewer` to preserve the warm-paper surface. Clicking internal links triggers `LocalSubstrateBackend::load_runbook_uri` (`local_backend.rs`), which canonicalizes paths strictly inside `docs/`.

---

## 5. Three-Gate Anti-Slop Loop (`style_lint`, `iced_test`, `iced-mcp`)

1. **Gate 1 — Static & Token Floor ([`style_lint.rs`](../../crates/infra-ui/tests/style_lint.rs)):** Enforces zero raw colors, `Theme::Dark`/`Theme::Light`, gradients, blurs, or italic headings across `main.rs`, `graph_iso.rs`, and all `view*.rs` modules, plus validates `MockBackend` edge-case fixtures (60-char URN, all 5 `TargetStatus` states, honest `—` vs `14 ms`/`38 ms`).
2. **Gate 2 — Headless Interaction & Snapshot Floor ([`visual_floor.rs`](../../crates/infra-ui/tests/visual_floor.rs)):** Uses `iced_test::Simulator` to assert zero overlap across both 2D zones/cards and 2.5D isometric slabs/labels, strict orthogonal Manhattan segments (`(du == 0) ^ (dv == 0)`), front-to-back `hit_test_iso`, `Inspector` fitting within `1024px`, tab/theme/`View: Iso` clicks, honest `—` metrics, Markdown AST rendering, and deterministic PNG `snapshot().matches_image(...)` across `1024x640` and `1440x900`.
3. **Gate 3 — Feature-Gated `iced-mcp` Bridge (`--features agent`):** [`agent_bridge.rs`](../../crates/infra-ui/src/agent_bridge.rs) compiles `iced-mcp` `0.3.1` strictly under `--features agent` (`!cargo tree -p infra-ui` in default builds) with a mandatory startup assertion refusing live runs unless `--mock`, `--simulate`, or `--allow-live-mutations` is explicitly passed. Companion agent configs live in [`.mcp.json`](../../.mcp.json), [`SKILL.md`](../../crates/infra-ui/.agents/SKILL.md), and [`flows/*.json`](../../crates/infra-ui/flows/).

### One-Time Host Setup for Live MCP Driving

```sh
cargo install iced-mcp-server
```

---

## 6. Live Host & Cluster Telemetry via `FabricO11y` (`v0.1.0-alpha.2`)

[`crates/fabric-telemetry`](../../crates/fabric-telemetry/) integrates [FabricO11y (`v0.1.0-alpha.2`)](https://github.com/kmosoti/FabricO11y/releases/tag/v0.1.0-alpha.2) as the local and cluster telemetry source without blocking the Iced UI loop or introducing heavyweight query engines into `infra-ui`:

```sh
cargo run -p infra-ui --target-dir target -- --fabric
cargo run -p infra-ui --target-dir target -- --fabric --fabric-data-dir /var/lib/fabrico11y
```

- **Strongly Typed `fabric.cli.v1` Schemas (`schema.rs`, `client.rs`):** Deserializes `snapshot`, `custody`, `blame memory`, `drift`, and `doctor` envelopes concurrently (`~20 ms` non-blocking collection on a 5-second cadence when viewing `live-host`). Initial `--fabric` startup performs a single bounded `fabric query metrics --since 5m --where name=host.mem.available_bytes --limit 24 --json` backfill while ongoing ticks append fresh samples into a 48-point rolling series.
- **Live 2.5D Host Scene (`topology.rs`, `model_scene.rs`):** Selecting `live-host · FABRIC` in the left `DEPLOYMENTS` rail renders `fabric-daemon` (`Switch`), `Spindle Custody` (`Lock`), `Fabric Server` (`Balancer`), top 4 cgroup v2 slices (`Rack`), top 4 grouped scoped agents (`Pod`), up to 4 mounted filesystems (`Drum`), and `zram0` (`Crate`) inside the shared isometric engine.
- **Cockpit Telemetry Surfaces (`view_telemetry.rs`, `view_fabric.rs`, `view_inspector.rs`, `view_tabs.rs`):**
  - Bottom `34px` vector strip switches automatically between simulation curves (`CONVERGENCE CURVE` / `LIVE IPv6 PROBE RTT`) and `FabricO11y` curves (`FABRICO11Y RAM AVAIL` + `FABRICO11Y CUSTODY & HEALTH`).
  - Right Inspector includes a `FABRIC O11Y` card with PSI averages, RAM/ZRAM utilization, Spindle custody frontier lag (`canonical/records`), daemon RSS/FD budget, Drift warning/critical counts, and a manual `Refresh` action.
  - Tab `4  Logs` prepends ranked `MEMORY BLAME TOP CONSUMERS` share bars, Five Pillars `drift` findings, and `doctor` health checks above cluster logs.
  - `--features agent` exposes read-only `fabric_telemetry` MCP queries (`agent_bridge.rs`), while `--mock` uses `mock_fabric_bundle()` deterministically.
- **NixOS Cluster Wiring ([`flake.nix`](../../flake.nix), [`nix/modules/fabrico11y.nix`](../../nix/modules/fabrico11y.nix)):** Configures `greenInfra.observability` with `role = "receiver"` (`spindle` + `fabric-server` on `:9100`/`:4318` over `wg0`) on dedicated [`observability.nix`](../../nix/nodes/observability.nix) (`[fd10:100::4]:9100`, 30 GB non-tmpfs storage) and `role = "collector"` on [`ctrl.nix`](../../nix/nodes/ctrl.nix), [`vcs.nix`](../../nix/nodes/vcs.nix), and [`agent-harness.nix`](../../nix/nodes/agent-harness.nix).

---

## 7. Deployed Services Navigator & Operational Dashboard

The cockpit Left Pane and `2  Overview` tab function together as a service-oriented operational dashboard across the full 28-node `moiric` deployment (`\$36.17/mo` across `node-ctrl`, `node-observability`, `node-vcs`, `node-agent-harness`, `node-ci-runner`, `wg0` mesh, and packed Drive vaults) as well as live host / bare-metal scenes:

- **Left-Pane `SERVICES` Navigator ([`services.rs`](../../crates/infra-ui/src/services.rs), [`view_sidebar.rs`](../../crates/infra-ui/src/view_sidebar.rs)):** Dynamically lists all active services (`Overview`, `Control Plane`, `FabricO11y`, `Agent`, `WireGuard`, `Spot CI`, `VCS & Drive`, `Storage & Mem`) with real-time health dots, service tags, asset filtering, and 2.5D isometric subgraph focus (`view_graph_iso.rs`, `scene_adapter.rs`).
- **Service Operational Dashboard ([`view_dashboard.rs`](../../crates/infra-ui/src/view_dashboard.rs), [`view_tabs.rs`](../../crates/infra-ui/src/view_tabs.rs)):** Combines a 4-card KPI header (`HEALTH`, `MONTHLY COST`, `LIVE PROOF`, `FABRICO11Y`) with service-specific control panels: clickable `DEPLOYED SERVICES` matrix (`All`), `[fd10:100::4]:9100` collector-to-receiver ingest pipeline (`FabricO11y`), `/usr/bin/bwrap` + secret invariant checks (`Agent`), interactive `wg0` peer table (`WireGuard`), `ChangeId` Spot superseding view (`Spot CI`), Drive bundler metrics (`VCS & Drive`), and `LoadCredential=` boundary card (`Control Plane`).
- **4-Node Live IPv6 Simulation ([`sim_live.rs`](../../crates/infra-ui/src/sim_live.rs), [`simulator.rs`](../../crates/infra-ui/src/simulator.rs)):** Converges all 28 `moiric` resources, streams ongoing steady-state mesh telemetry pulses across `wg0` -> `node-observability`, and verifies real loopback custody ingestion from all 4 cluster origins (`node-ctrl`, `node-vcs`, `node-agent-harness`, `node-observability`, `lag == 0`).

---

## 8. Module Inventory (`<= 350` LOC Cap)

- **`crates/iso-diagram` (Zero-Dep Engine & CLI):** `model.rs`, `builder.rs`, `dsl.rs`, `layout.rs`, `layout_tiers.rs`, `routing.rs`, `projection.rs`, `svg.rs`, `svg_palette.rs`, `catalog.rs`, `assets/{mod,compute_storage,network_client}.rs`, `bin/iso-render.rs`
- **`crates/fabric-telemetry` (FabricO11y Adapter):** `schema.rs`, `client.rs`, `topology.rs`, `mock.rs`, `lib.rs`
- **Tokens, DTOs, Services & MVU Core:** `tokens.rs`, `snapshot.rs`, `services.rs`, `scene_adapter.rs`, `keymap.rs`, `model.rs`, `model_scene.rs`, `palette.rs`, `widget_ids.rs`
- **Backends & Simulator:** `backend.rs`, `local_backend.rs`, `mock_backend.rs`, `simulator.rs`, `sim_types.rs`, `sim_live.rs`
- **Isomorphic Dual-Projection Canvas:** `graph_shapes.rs`, `graph_layout.rs`, `graph_iso.rs`, `view_graph.rs`, `view_graph_iso.rs`, `view_graph_iso_draw.rs`, `view_graph_overlays.rs`
- **Steam-Inspired Chrome, Dashboard, Telemetry & Entry:** `view.rs`, `view_chrome.rs`, `view_sidebar.rs`, `view_dashboard.rs`, `view_telemetry.rs`, `view_fabric.rs`, `view_tabs.rs`, `view_inspector.rs`, `view_palette.rs`, `cli.rs`, `agent_bridge.rs`, `main.rs`

## References

- [`FabricO11y` (`v0.1.0-alpha.2`)](https://github.com/kmosoti/FabricO11y/releases/tag/v0.1.0-alpha.2) — Lightweight Rust/eBPF + `spindle` custody telemetry daemon
- [Nutlope/hallmark](https://github.com/Nutlope/hallmark) — Anti-AI-slop design craft & Floor gates
- [Iced 0.14 (`iced_rs`)](https://docs.rs/iced/0.14.0/iced/) & [`iced_test`](https://docs.rs/iced_test/0.14.0/iced_test/)
- [`allient/iced-mcp`](https://github.com/allient/iced-mcp) — Agent inspection, queries, fixtures & flow replay
- [`nucleo-matcher`](https://docs.rs/nucleo-matcher/latest/nucleo_matcher/) — High-speed fuzzy matcher
