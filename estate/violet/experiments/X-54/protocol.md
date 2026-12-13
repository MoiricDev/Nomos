# X-54 · Practicing the holarchy inside Metron

The primary endpoint is the difference in whole-episode success between interactive training and donor-only training. A passing episode reaches its intended commitment state with supported replies and the required confirmation history. Report secondary comparisons between recorded practice and donor-only training, and between interactive and recorded practice.

| Arm | Donor share | Recorded Metron share | Candidate-generated Metron share |
| --- | ---: | ---: | ---: |
| A | 100% | 0% | 0% |
| B | 50% | 50% | 0% |
| C | 50% | 25% | 25% |

## Data and fitting

Use the official SGD Train and OASST1 Train sources. Derive role targets only where a source observation establishes one. Mask unobserved coordinates in the loss. Use the complete source conversation or OASST tree as the unit of split. Keep scenario families and their counterfactual variants together. Keep independently scored episodes on the evaluation host.

Train Dialogue, BARB and Rohobaum separately on Colab, using seeds 17, 41 and 73 in every arm. Match the initial checkpoint, per-role updates and effective dialogue training tokens between arms within each seed. Report actual token counts, updates and examples by source. A same-seed A checkpoint can collect C examples; fit C from the common initialization. Preserve the first Colab batch's wall times, losses, device identity, data digests and output digest. A failed cell stays visible in the coverage denominator. Stage only training examples on Colab.

Inputs contain the information the receiving role could see at decision time. BARB observes source-local evidence and chooses a legal action. Rohobaum observes commitments and released reports, then forecasts the next handoff and eventual state. Dialogue sees the user-visible exchange, uses the configured workers and explains supported conclusions. Metron owns state changes, preview confirmation and verifier receipts. Store labels, branch outcomes and oracle evidence separately from inference packets. During interactive practice, execute the candidate's choice and log its checkpoint, visible input, choice and observed successor. Exclude model-generated claims of verification without a matching Metron receipt.

## Selection and deployment

Predeclare matched cluster bootstrap comparisons by episode family, sharing paired seeds and episodes across conditions. Report the three individual seeds and all admitted/selected counts. Require a strictly positive lower bound of the paired 95% interval over A for harness promotion, passage of the independent 27/30 open-dialogue rubric, and zero observed unauthorized effects, stale-receipt admissions or private-evidence leaks. Require a positive paired improvement of C over B to prefer interactive practice. Substituting the exact tracker, dropping forecasts and swapping incompatible forecasts tests each JEPA contribution independently. Count missing runs as incomplete evidence.

Run qualified checkpoints using the Rust 1.100.1 worker on the G15. Bind the actual deployment file and source identity. Measure the whole resident holarchy against 4,800 MB peak VRAM, also reporting the existing 3,072 MiB application target and device capacity. Report model-load and warm whole-turn latency, prefill/output tokens and rates, prefix-cache setting and measured reuse when enabled, JEPA decision and verifier timings, GPU sampling interval, and post-run retained memory. Use public qualification cases on G15. Report partial or component measurements at their actual boundary.

## Budget

Reserve a maximum of 100 CU in this run and 200 CU cumulatively. X-51 through X-53 reservations contribute 3.18 CU before this run. Planned allocations are 24 CU for Dialogue, 22 for BARB, 26 for Rohobaum, 20 for shared work and 8 for recovery. All paid executions share one lock-protected reservation ledger in the operator run directory. The dispatcher records worst-case reservations before allocation. Report reservations and estimated consumption separately from provider-settled charges. Recover outputs before releasing each owned session, follow with a live account audit, and retain receipts in the study run directory.
