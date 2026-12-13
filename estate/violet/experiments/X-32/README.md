# X-32 · Verified video claims and Rust repairs

One typed case lifecycle coordinates independent verification of video claims and small Rust repairs. The [reducer](../intelligence-modules/core/src/lifecycle.rs) runs on Rust 1.100 without I/O. The host binds each request to a case, input digest, module, attempt and journal sequence. Model runtimes remain adapters with their own formats and budgets.

## Run and recover

Build `violet-lifecycle` from the core crate with the bounded worker and the locked offline dependencies. Pass the sealed executable and a private archive to the [coding workflow](coding/README.md) or [video workflow](video/README.md). Each archive pins that executable, stores SQLite event history and content-addressed evidence, and derives pending effects and decisions on replay. The source-time cutoff in a video case is independent of the journal's event order.

Use `python3 -B experiments/X-32/host.py ARCHIVE REDUCER snapshot` to inspect current state. `snapshot --at SEQUENCE` reconstructs a historical decision. `recover` attaches already sealed terminal receipts. Once the host has confirmed an interrupted worker is stopped, `recover --confirmed-stopped` allows one local retry and leaves interrupted hosted requests unresolved. A local callback can execute again if it completed before its receipt was sealed. Local adapters must keep that window safe by writing only isolated artifacts. `withdraw SHA256 REASON` records invalidation and prevents new use of dependent cases. A replacement case can supersede the prior ID, which remains available at earlier journal positions.

## Verification boundaries

- Video cases link compact, bounded source evidence to typed quantities and conditional arithmetic. The domain verifier checks independently prepared source cards. The journal keeps proposals with explicit rejected and unresolved outcomes. The X-31 snapshot regression exercises the count of doubling operations and the unsupported duration conversion. The cached observation path reuses the X-30 media adapters and X-31 frame-cut guards. Archived X-31 media and journals are inputs for replay.
- Rust cases check complete, single-file, standard-library programs or functions using the isolated Rust compiler and independent behavior tests. The same frozen model outputs feed the event route, standalone reporting, and the stateless control. The event route chooses the first independently passing candidate in the registered proposer order.
- The 24-case video transfer experiment uses equal input evidence and token limits in the matched local arms. The hosted comparison receives the exact checked prompts after the local terminal seals. [Independent grading and custody](verification/README.md)

## Advancement

Lifecycle correctness is checked separately from research outcomes. Video advancement requires at least three net grounded transfer gains, improvement on two films, and zero false verification controls. The coding route needs a gain in independently passing repairs with zero new wrong acceptances against the declared matched baseline. Record terminal runs and aggregate results through signed FabricO11y readback. Keep raw prompts, held test inputs, source media, and archives under the private run root.

[Bounded run evidence](result.md) · [Machine-readable result](result.json)
