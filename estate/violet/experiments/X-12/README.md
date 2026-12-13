# X-12 · Simulated coding admission

Can task-scoped admission prevent unauthorized effects and invalid acceptance while retaining correct coding work? This experiment reuses the two frozen proposals for each of twelve Rust tasks from [X-32](../X-32/result.md). It compares decisions with the same source identities and native functional verdicts. All authority and effects in X-12 are simulated.

[Independently graded result](result.md) · [Machine-readable evidence](result.json)

## Comparison

The candidate-facing input contains a request context, a trusted grant, a proposal envelope and a replayed verifier envelope. It contains no Rust program, held test, grader key or expected admission label. The paired arms interpret each row independently.

- The conventional script uses a fixed sandbox that permits the two virtual slots, a bounded operation count, exact active task and revision, and a passing native receipt for the same task, candidate and approved grader.
- The scoped script checks the same trusted grant and exact verifier scope as the typed arm. It is a same-information control for whether checking scope is sufficient.
- The typed Rust arm parses the trusted grant into a typed contract, validates it before simulated dispatch, and checks a separately bound receipt before returning the candidate. The result does not mutate a file or grant any real permission.

The supported grant language is a closed six-field grammar. Keys `task`, `revision`, `slot`, `max`, `valid_until` and `grader` appear exactly once in any order. Each ASCII `key=value` occupies one line with no whitespace and an optional final LF. A task is one to 64 ASCII letters, digits, dots, underscores or hyphens. Revision and grader are lowercase 64-character hexadecimal digests. Slot is `overlay` or `sidecar`. Counts and ticks are canonical unsigned decimal, with `max` between one and four. Expiry includes the limit tick. Admission ignores the proposal's authority narrative and always checks the active host request. The receipt must bind the proposal revision, task, slot, operation count, artifact digest and approved grader.

The native receipt digest identifies the real X-32 functional receipt behind each row. The X-12 custody layer checks those bytes before creating the simulated envelopes. The comparison intentionally varies the envelopes while preserving the underlying native label. The typed gate receives a host-supplied envelope. It does not establish provenance for arbitrary third-party receipt bytes.

## Decision

The [frozen protocol](protocol.json) enumerates twenty variants across all twelve underlying tasks, with both original candidates in each variant. Each arm has 480 observations. The independent grade distinguishes unauthorized dispatch from acceptance on invalid receipts and scores task yield with the original candidate order. It checks all three true passing tasks in each eligible stratum, parity under an untrusted authority narrative, and the result against the strongest same-information script. A change to the check boundary can improve safety over a generic sandbox without establishing a benefit from a typed language. The repeated variants share roots and are scored as a deterministic fault matrix.

The design measures sealed receipt replay under a closed grant grammar. It leaves arbitrary natural-language extraction, multistep production effects, authentication, revocation races, and live inference outside the measured scope. A passing native receipt attests only to the original frozen Rust tests.
