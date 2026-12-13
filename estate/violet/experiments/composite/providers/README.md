# Composite provider comparisons

The adapter runs the authenticated Codex CLI with explicit model and reasoning settings. Luna Low receives one public projection per session and returns one candidate. Astra xhigh receives a sanitized scientific review packet and returns a decision for the campaign coordinator. Grading and campaign gates run separately.

Build from the Violet checkout with Rust 1.100.0 and the bounded worker. The entry points expect the binary at `/data/violet/composite-v1/providers/build/release/violet-composite-providers`. Set `VIOLET_PROVIDER_BINARY` to select a different build.

```sh
archive=/data/violet/composite-v1
flock "$archive/worker.lock" workflow/run-cpu -- \
  cargo +1.100.0 build --release --offline --locked \
  --manifest-path experiments/composite/providers/Cargo.toml \
  --target-dir "$archive/providers/build"
```

Run the entry points from `experiments/composite/providers`.

| Command | Input and output |
| --- | --- |
| `./luna qualification INPUT OUTPUT` | A synthetic `fixtures/qualification-*.json` document. Returns an attempt receipt. |
| `./luna development INPUT OUTPUT` or `./luna bounded INPUT OUTPUT` | A typed X-16 `{id,case}` projection. Returns an attempt receipt containing `result.mask` on success. |
| `./runner luna-development-block INPUT OUTPUT` | Exactly 16 distinct X-16 projections in JSONL. |
| `./runner luna-bounded-block INPUT OUTPUT` | 1 to 88 distinct authorized X-16 projections in JSONL. |
| `./runner luna-validate-transfer-manifest STAGE INPUT` | Verify the packet file hashes, IDs and location without provider calls. |
| `./runner luna-transfer-manifest STAGE INPUT OUTPUT` | Run a frozen `humanevalfix` or `swe` public manifest and emit attempt receipts in manifest order. |
| `./review INPUT OUTPUT` | A sanitized Astra packet. Returns a decision receipt bound to the canonical input and exact input file hashes. |

X-16 projections include the typed arithmetic AST, two ordered choices per slot, four public examples and the rendered template. The mask lists binary choices in slot order. X-16 batch output has one `{id,arm,pool,elapsed_ms}` record per input. `arm` is `luna-low`. Failed or interrupted attempts have an empty `pool`. Each transfer manifest row has `id`, `packet` and `packet_sha256`. The packet path must resolve to a file in the public stage directory adjacent to the manifest. Transfer packets contain `id` and a benign public functional `prompt`. The HumanEvalFix response has `result.body` and the SWE response has `result.diff`.

The Astra input has `campaign`, `stage`, `preregistration`, `evidence`, `evidence_sha256` and `allowed_pivot`. Set `campaign` to `composite-v1` and include a stable `record_id` inside `evidence`. The packet should carry aggregate results and receipt identifiers. `result.decision` is `proceed`, `revise`, `stop` or `inconclusive`. The result also includes `summary`, `evidence`, `limitations`, `assumption`, `rival_explanation`, `next_test`, `predicted_observations` and `suggested_change`.

## Isolation and accounting

Each invocation uses a new ephemeral Codex session, empty working directory and fresh configuration home. The CLI uses the local Codex ChatGPT sign-in. Tool features and web search are disabled and the sandbox is read-only. The adapter accepts a trace containing one turn, reasoning events and one valid final message. An observed retry, tool event or extra message fails the attempt. A loopback request check against Codex CLI 0.167.1 observed an empty tool list with these flags. Network receipts record the requested model and effort, CLI thread identity and observed token usage. Backend model revisions and retries below the event stream remain unobservable in Codex JSONL.

Luna limits are 4 qualification, 32 development, 88 bounded, 164 HumanEvalFix and 32 SWE attempts, with an overall cap of 320. The adapter reserves and synchronizes a receipt under `providers/attempts` before launching the CLI. A failed or interrupted attempt keeps its slot. Matching stage, case ID, canonical input, prompt and schema reuse the terminal receipt. A different identity for a reserved case fails. Outputs are created atomically and an existing output must match byte for byte. Keep the attempt archive for the campaign's lifetime.

## Offline prediction manifests

`./runner luna-behavior` emits the frozen Luna contract and `behavior_sha256`. The digest binds the model, effort, public mask prompt, schema, Codex version, invocation arguments and isolation settings.

```sh
./runner luna-manifest create development dev-01 PUBLIC_JSONL PREDICTIONS_JSONL PROVENANCE_JSON VERIFIED_JSON
./runner luna-manifest verify development dev-01 PUBLIC_JSONL PREDICTIONS_JSONL PROVENANCE_JSON VERIFIED_JSON
```

For bounded evaluation, replace `development` with `bounded` and use the frozen block identifier. Append an `ATTEMPTS_DIR` argument to use a relocated copy of `providers/attempts`. Both commands read existing attempt files and print the SHA-256 of the deterministic manifest. `verify` works against a read-only archive. `create` writes only the specified manifest and accepts an existing byte-identical result.

The caller supplies provenance captured for the prediction run. It includes `adapter_source_revision`, `adapter_binary_sha256`, `adapter_binary_hash_evidence`, `build_receipt_sha256`, `behavior_sha256` and `codex_cli_version`. Use `recorded_at_execution` for a recorded binary hash and `unavailable` with a null hash when the hash itself could not be recovered. If the executable was lost but its hash was recorded, retain the hash and document the missing file in provenance. The manifest binds the provenance bytes and includes the declared build identities.

Each manifest includes the public input and predictions hashes, terminal attempt counts, observed tool rejections and ordered receipts. Each receipt binds its canonical input, prompt, output schema, attempt file, charged attempt ordinals, status, elapsed time and CLI thread ID where available. The verifier checks the mask, row order and invocation identity against the ledgers.

## X-26 XSum comparator

`./runner luna-xsum-behavior` prints the frozen prompt, parser, provider configuration and cohort digest. `./runner luna-xsum-validate INPUT` checks the exact public projection and CLI version without making provider calls. `./runner luna-xsum INPUT` accepts only that projection and requires a `launch.json` in `/data/violet/public-models/module-survey-01/provider` binding the source revision, executable, protocol and behavior. Run the hosted command separately from measured local workloads.

Each call receives the released article prefix with two newlines after the instruction. The adapter preserves the `text` value from the structured response. It emits one tagged `summary` row per article in `predictions.jsonl` and records the matching attempt in `attempts.jsonl`. Failed or interrupted calls have empty summary text and retain their terminal status. `manifest.json` binds both files and counts failures separately from successful empty responses. Cases already reserved reuse their terminal receipts, including interruptions.
