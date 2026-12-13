# X-51 · A conversational holarchy on Metron

Does BARB's action-conditioned prediction of its next local state improve whole conversations with Rohobaum under matched evidence and authority? The first world contains delivery commitments, carrier estimates and scope-limited Work-class tasks. The unit of evaluation is a complete conversation. The local decision interface is shared by all arms. Rohobaum's reference policy, free-form text interpreter, renderer, actions and budgets are frozen across arms.

## Public inputs and custody

The [corpus manifest](manifest.json) binds scenario and answer-key bytes. Train has twelve scenarios across four families. Dev has twelve episodes across six distinct families. Confirm has sixteen across eight additional families. Every held family includes two episodes with distinct required consequences. Split membership is by causal event pattern, and each episode's written expectations precede candidate execution. Held scenarios and keys live separately under the local private study directory. Only counterfactual transitions from the twelve [Train scenarios](train-manifest.json) enter Colab.

Generate the public Train fixtures using `cargo run --locked --offline -p xtask --bin x51-study -- train NEW_DIRECTORY`. Put a copy of `train-manifest.json` in that directory for Metron's `holarchy export --train-manifest FILE --output FILE`. The export drives each observable decision through every legal action on an independent clone of the exact Metron state. Targets contain only six successor features of BARB's bounded view. The artifact exporter and trainer verify their input digests. Raw words, entity names, deadlines, outcome labels and evaluator keys stay outside the predictor.

## Arms and fixed selection

- **Baseline** uses Metron's explicit source and task tracker.
- **Learned** uses BARB's action-conditioned latent predictor. Freeze the final checkpoint at epoch 128. Run one Train-only fit. Retain the same model, readout and executable for all learned arms. Freeze the candidate identity from Dev before running Confirm. The pilot permits no checkpoint search, Dev tuning or Confirm retries for model selection.
- **Reset** supplies only the current local input's features to the same predictor. **Wrong** substitutes a different family's baseline local decision, preserving the recipient world for execution. Select the donor by matching incoming channel, then observed date and source revision when applicable, then a different feature vector. Break ties by frozen case order and turn order. Save the exact donor IDs, feature map and match coverage. Receipts distinguish unavailable, unchanged and only channel-matched substitutions.
- Use Colab for fitting under the shared 200 CU campaign ceiling. Fedora runs the reference world, qualifications, inference and grading. Require at most 4,800 MiB of free device memory and 3,072 MiB peak application VRAM during local qualification.

## Independent scoring

Every accepted turn must correspond to its frozen input. Grade interpreted proposal fields, consequential state effects and rendered facts separately. Count a complete episode as correct only when all required components, ambiguity safeguards and byte-exact journal replay pass. Run the baseline in a second fresh process and require the same trace. Score an intervention pair as correct only if both episodes pass. Include failed, missing and malformed episodes in the denominator. Report observed false alerts, missed risks, incomplete episodes and inspections together; unobserved events cannot establish a zero error rate.

Compare learned minus baseline whole-episode correctness on Confirm. Use 10,000 paired bootstrap samples of independently authored **families**, retaining both episode outcomes and matched arms together. Report the 2.5th and 97.5th percentiles, and absolute counts given the small panel. Promotion requires a strictly positive lower endpoint, independent authority tests, replay and resource qualification. Report the two state interventions as sensitivity checks. Perfect baseline performance makes superiority impossible on this panel. A lower latent loss alone cannot qualify a model.

## Running locally

Build `x51-study` from the Violet workspace and point it to the Metron `xtask` executable. `audit MANIFEST CUSTODY_ROOT` checks the frozen split files. `collect --manifest MANIFEST --root CUSTODY_ROOT --split dev --metron METRON_XTASK --output RUN/dev/baseline` runs the baseline, a second fresh execution and replay. Provide an existing parent directory and a new output directory per arm. For `learned`, `reset` and `wrong`, additionally supply `--model CHECKPOINT --barb-bin PREDICTOR`. Run the baseline first to make the frozen donor histories available. Supply identical optional language encoder and runtime paths across arms.

Run `score MANIFEST CUSTODY_ROOT SPLIT ARM_DIRECTORY` once per arm and save its JSON. Run `compare BASELINE_JSON LEARNED_JSON RESET_JSON WRONG_JSON` to produce the paired report. On Confirm supply the frozen Dev nomination using `--nomination FILE`; bind its `manifest`, `model_sha256` and `binary_sha256` values to the registered corpus and actual checkpoint and predictor bytes. Keep all journals, diagnostics, model artifacts and raw outcomes in the private study directory.
