# Native Rust operator completion with released coding models

The [protocol](protocol.md) and [ordered cohort](cohort.json) predate candidate inference. Thirty published Exercism examples each supply one masked `+/-` or `==/!=` site. The cohort excludes the union of exercises admitted by the two earlier X-25 staging attempts and full-source matches to the retained HumanEvalPack references. These public tasks may appear in model training data.

The candidate sandboxes receive only the answer-free source projection, pinned checkpoint and runtime. The native grader executes both choices in the full original program with the published Rust tests. Multiple choices can receive native credit when the test suite accepts both. Model prompts and readout coordinates differ between the two released models, so cross-model counts describe the fixtures and these adapters.

The first replay stopped when the inherited native classifier returned a generic runtime error for the alternate Collatz program. Both attempts in the retry diagnostics produced byte-identical Rust stack-overflow logs. The repeated test command returned exit 134 (SIGABRT). The archive retains the first worker receipt and retry diagnostics. The executable criteria, questions and prediction bytes were fixed before grading.

## Native results

All 30 canonical programs passed. Of the 30 alternate programs, one passed, 26 completed with failing tests, two failed to compile and one overflowed its stack. All model arms had zero argmax ties. The [result](result.json) binds the paired scores and the terminal receipts. The [atlas claims](claims.json) describe the tested scopes.

| Release and intervention | Native passes |
| --- | ---: |
| Open-dCoder, original retained suffix | 24/30 |
| Open-dCoder, equal-length space-token suffix | 23/30 |
| Open-dCoder, seam mask, either suffix | 21/30 |
| Open-dCoder, layer 23 projection zeroed, original suffix | 24/30 |
| Open-dCoder, layer 23 projection zeroed, neutral suffix | 16/30 |
| Open-dCoder, projection restored | 24/30 |
| Qwen Coder, parent, target and sham | 21/30 each |

Open-dCoder's true suffix changed seven choices and improved the mean canonical-token margin by 4.27 logits relative to the same number of space tokens. Binary log loss fell from 0.6103 to 0.3556. The native comparison had four wins and three losses (exact one-sided `p = .50`). Blocking right-flank access at the seam yielded zero logit difference between suffix identities across all 30 cases. Hooks observed the seam mask in layers 0–23 on the first case. The restricted and full shifted heads agreed within `1.91e-6` on that case.

Zeroing all 802,816 entries of `model.layers.23.self_attn.o_proj.weight` in the loaded model changed two real-suffix choices, fixing one previously failing program and breaking one previously passing program. The suffix effect on canonical margin changed by a mean absolute 0.965 logits per case. The secondary zero-projection real-versus-neutral comparison had 10 wins and two losses (nominal `p = .0193`), with the same real-suffix pass count as the unmodified model and a lower neutral-suffix pass count. Restoring the projection recovered its original BF16 fingerprint and all original logits exactly. The runtime edit groups the whole projection, so the result cannot locate a particular head or channel.

Qwen's reloaded final-gain edits matched their signed restricted-margin predictions on all 30 cases. Maximum error was `1.23e-6` for `model.norm.weight[718]` and `1.25e-6` for its magnitude-matched `[752]` sham. The three immutable checkpoints returned the same 30 choices and native results (both target comparisons `p = 1`). Neither release cleared its registered native gain criterion.

The bounded CPU worker took 129.42 seconds and peaked at 3.76 GB for all seven Open-dCoder arms. Each arm used a total of 16.48–16.89 seconds in forward calls. Qwen's three arms took 93.24 worker seconds and peaked at 4.09 GB, with 24.01–25.22 sandbox seconds per checkpoint including load. Open-dCoder truncated 14 prompts and Qwen truncated 18 under their respective 256-token policies. The native replay took 8.77 worker seconds, including one repeated native process after the stack overflow.

## Replay

The immutable cohort manifest binds public rows, private cases and the admission audit. The staged data, checkpoint and runtime hashes, native scores and all worker receipts live under `/data/violet/public-models/capability-atlas-01/coding/`. The pinned checkpoints come from the public-models registry. The exact parameters are in the terminal worker receipts.

1. Run `stage.py` against the pinned clean Exercism checkout, the retained X-25 and HumanEvalPack manifests, and the Rust 1.100.0 toolchain. The new run must reproduce the question, grader and admission-audit hashes in `cohort.json`.
2. Run `infer.py` separately for `qwen` and `dcoder`, passing only the staged `cases.jsonl` path and the pinned registry and Python venv. Each model receives the projected cases on stdin inside the existing offline sandbox.
3. Run `grade.py` against the archive and toolchain after both prediction receipts are terminal. It verifies the content hashes and Qwen margin arithmetic before replaying both reconstructed source choices.

Use a fresh private output archive and unique worker receipts for each replay. Hold `/data/violet/public-models/module-survey-01/cpu.lock` around every `workflow/run-cpu` command.
