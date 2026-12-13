# `infra-ui` Agent UI Verification Skill (`iced-mcp`)

Use this guide when driving or inspecting `crates/infra-ui` via the `iced-mcp` server.

## One-Time Server Install

```sh
cargo install iced-mcp-server
```

## Mandatory Safety Rules

- **Always launch with `--features agent` paired with `-- --mock` or `-- --simulate`.**
- **NEVER pass `--allow-live-mutations`** unless the user explicitly asks to drive live GCP / production infrastructure. Without `--mock`, `--simulate`, or `--allow-live-mutations`, the agent build refuses to start.

```sh
cargo run -p infra-ui --features agent --target-dir target -- --mock
cargo run -p infra-ui --features agent --target-dir target -- --simulate
```

## Available Fixtures (`load_fixture` / `ICED_MCP_FIXTURE`)

- `mock-edge-cases`: Deterministic 6-target fixture testing 60-char URN display names, all 5 `TargetStatus` variants, honest unmeasured metrics (`—`) alongside `14 ms` / `38 ms`, graph edges, and a native Markdown runbook.
- `simulate`: Full 24-node `ReconcilerCore` FSM live animation topology.

## Stable Widget IDs (`crates/infra-ui/src/widget_ids.rs`)

Prefer `#id` selectors over coordinates or mutable substrings:
- `#green-infra-topbar`
- `#green-infra-left-rail`
- `#green-infra-library-scroll`
- `#green-infra-center-pane`
- `#green-infra-inspector-pane`
- `#green-infra-runbook-scroll`
- `#green-infra-palette-input`

## Verification Workflow

1. Load a clean starting fixture (`mock-edge-cases` or `simulate`).
2. Exercise the target UI workflow using `click`, `press_key`, `type_text`, or `run_app_action` (`select_tab`, `toggle_theme`, `inject_drift`).
3. Verify domain state via `state` and read-only `query` (`selected_target`, `topology_summary`).
4. Run `diagnose` / `expect_no_diagnostics` with `["overlap", "clipped", "text_overflow", "duplicate_id"]`.
5. Replay saved flows from `crates/infra-ui/flows/` (`palette_jump.json`, `simulate_drift.json`).
