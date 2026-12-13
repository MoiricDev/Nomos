# X-53 · Service call prediction and grounded handoff

## Question and status

Can two separately trained, small future-prediction classes use a shared frozen RoBERTa encoder and X-52's 64-dimensional predictor design to forecast recorded service-call outcomes and subsequent user-frame status in conversational traces?

This protocol defines a prospective experiment, not a result. The classes have separate task heads, training examples, checkpoints, and evaluation. BARB forecasts the result of one visible service call. Rohobaum forecasts the next or third same-service user-frame status after receiving a grounded BARB report. Neither prediction executes a call, changes a world, or establishes a fact beyond its recorded replay trace.

## Data and split custody

- Training data is the official Schema-Guided Dialogue (SGD) Train split only. Pin the official release/revision, archive digest, exporter revision, schema inventory and published dialogue IDs before extraction. Train, Dev, and Test membership must be audited against the publisher's IDs; no conversation may cross splits. Dev is for local development and diagnostic coverage only. Test and its labels/keys remain sealed from fitting, checkpoint choice, threshold choice and prompt/configuration tuning.
- Use publisher order and retain up to 64 common Train dialogues per service. Keep every eligible Train dialogue with an empty BARB outcome or an inactive Rohobaum outcome at either scored horizon. Keep those cases outside the common quota. Freeze per-service counts and case IDs before fitting. Namespace publisher IDs by split because the raw IDs repeat.
- A training example is one eligible *logged* service call in a dialogue. Eligibility requires a single unambiguous service, recorded method/arguments, a recorded outcome status and an auditable association to its dialogue turn. Include at most one example per dialogue: choose the earliest eligible call in publisher trace order. This makes the dialogue, not the call, the sampling unit and prevents long dialogues from dominating. Record excluded dialogue IDs and reasons. Do not synthesize calls, outcomes, missing results, or alternative futures.
- The X-52 calibration used ABCD Train and is separate prior work. Reuse its frozen RoBERTa-base-class encoder and 64D signed-target/predictor implementation as an initialization/design, not its task-trained weights or labels. Pin the actual encoder/config/code hashes and X-52 predictor source revision before the X-53 upload. Train distinct BARB and Rohobaum heads/checkpoints on their respective targets; no shared fine-tuned head or cross-class checkpoint selection.

## Class interfaces and targets

### BARB: logged-call result forecast

Input is the dialogue prefix through the user/system evidence immediately before the selected call, plus that call's visible method and arguments. It may not see the recorded result, subsequent turns, annotations, schema descriptions derived from the target, or any later report. Encode the bounded prefix and call with the frozen encoder; use the X-52 64D predictor to forecast the registered result representation.

The report distinguishes recorded result from recorded non-result (including explicit failure, empty/no-result, and not-recorded only where the trace encodes these as distinct outcomes). Predict the exact trace outcome class and its codebook representation. Horizon `h=1` is the selected call's immediately recorded outcome. `h=3` is the recorded result of the third subsequent same-service call when available; otherwise mask the target and report it unavailable. Never infer a missing result from dialogue plausibility.

### Rohobaum: grounded same-service user-frame status

Input is the prior full bounded dialogue prefix through a grounded BARB observed report. The report must be generated from, or faithfully transcribed from, the actual simulator/replay trace and identify the call and observed outcome. It must not contain a predicted BARB result in place of the recorded result. Keep all future user turns and target status fields out of inputs.

Predict the next (`h=1`) and third (`h=3`) subsequent user-frame active/inactive status for the same service, using only status explicitly recorded in the replay. If the required same-service opportunity or explicit status does not exist, mask that horizon and report it unavailable. The BARB trace is the grounding source for handoff: retain trace IDs linking dialogue, call, observed report, and subsequent user frames. These forecasts advise the existing simulator/reference policy; they have no authority to execute actions or mutate the trace.

### Codebooks and representation

Encode the exact two declared target strings per class with the pinned frozen encoder. Use the resulting vectors to balance the objective between represented classes at each horizon. Freeze normalization, class inventory, unknown/ambiguous handling, and codebook bytes before Dev inspection. Map the recorded target text/status to its code; no target-side codebook lookup, future text encoding, or evaluation-derived class is available at inference. The 64D target representation, projection and normalization are fitted/frozen from Train only. Keep codebooks and projection hashes in the receipt. Report unknown targets rather than mapping them to a convenient class.

## Compute and phased execution

The cumulative Colab campaign ceiling is **200 CU including X-52's 1.00 CU reservation**, so X-53 may reserve at most 199 CU and must also respect actual remaining account balance. Before each reservation, record cumulative reservations, measured/estimated remaining balance and proposed cap. Do not treat unavailable final billing as zero usage.

1. **Local freeze and audit (0 CU):** Pin source, split IDs, per-service quotas, eligible-row manifest and hashes, encoder/predictor identities, target definitions/codebooks, metrics, local Dev plan, resource limits, and stop rules. Inspect the exact upload and verify that it contains eligible Train rows only. Confirm no Dev/Test IDs or labels are present.
2. **Staged Train fit:** Run the two distinct classes in separate Colab sessions with a one-CU reservation each. Both fit on the full frozen quota for their class. Fit two matched arms per class for 12 epochs with hidden width 192, using the same targets and action metadata. The text arm also receives the dialogue context. The attempt must finish both fits, produce finite losses/gradients and loadable checkpoints, and emit reproducible hashes and resource receipts. This is a calibration fit, not a benchmark. Do not spend a later allocation unless both fits complete successfully and teardown is verified. If 10 CU is insufficient, record the failure and revise the plan before any further reservation; cumulative use remains within the overall 200 CU ceiling.
3. **Local Dev development (0 CU):** Score a frozen Dev challenge on Fedora CPU. Include all eligible rows with a rare label at either horizon and the first six other rows per service. This deliberate enrichment measures performance on difficult cases and changes prevalence. Use public Train prefixes for the G15 deployment smoke and log separate resource measurements. Dev can expose implementation errors and coverage limitations, but cannot be used for repeated checkpoint search or selecting whichever run looks best. Freeze one checkpoint per class and all decoding/configuration before opening Test.
4. **Sealed evaluation (0 CU):** An independent scorer evaluates the frozen checkpoints once against the authorized replay records and sealed labels. No Test upload, gradients, model selection, threshold adjustment, or retry after seeing scores.

If any custody, split, fitting, reproducibility, or teardown condition fails, stop and preserve the attempt. Reserve only actual Colab training time; do not run training locally. Record attempted and failed reservations and runs.

## Evaluation and controls

Score only factual, recorded replay outcomes. Every scored forecast must join to the exact frozen dialogue/call/user-frame IDs and use only its allowed prefix. Reject counterfactuals, simulated-but-unrecorded futures, hypothetical outcomes, and general claims about services or unseen users. Distinguish observed accuracy from coverage: list all eligible, scored, masked, unknown, malformed, and missing forecasts in denominators.

For each class and horizon, compare the frozen predictor to:

1. the majority-class forecast computed from its training quota;
2. persistence, which repeats the latest explicitly observed same-target status/outcome where defined.

Use identical eligible examples for paired comparisons. Report raw confusion counts and accuracy, per-class precision and recall (including zero-support classes as unavailable), macro-F1, and forecast coverage. State class prevalence because imbalance can make accuracy misleading. Report paired accuracy differences with dialogue-level bootstrap intervals; resample dialogues, not calls or turns. Keep BARB and Rohobaum results and their horizons separate. Report seen versus unseen service schemas separately; “unseen” means a schema absent from the frozen Train fit, and disclose the number of services and dialogues in each group. No improvement threshold or significance claim is implied until fixed before Test access.

The simulator/replay trace is the authority for handoffs. Audit a sample and report counts for missing or mismatched BARB call-to-report and report-to-user-frame joins. Predicted outputs may be displayed as advice, but scoring an advice forecast never applies it to simulator state. Report no task completion, causal effect, or autonomous action capability from forecast scores.

## Local inference and evidence

On G15, run each frozen class on CPU with CUDA hidden. Report cold process startup and warm per-example inference latency separately, with sample count and input-length distribution; measure peak RSS and retained VRAM. Include the encoder, codebook, predictor, decoder and process overhead in memory scope, and state the measurement boundary/tool. Record missing outputs and failed runs. Do not infer interactive latency from batch throughput.

Each receipt binds source revision and archive hash, split-ID audit, quota and selected-row digests, codebook/projection hashes, encoder and predictor code/config hashes, separate checkpoint hashes, trainer revision, seed, optimizer/epochs, token/window limits, CU reservations and available billing evidence, Colab hardware/runtime and verified teardown, local binary/runtime identity, and all deviations. Do not report donor reproduction, model quality, coverage, schema generalization, or speed until measured on the specified evidence.

## Stop and interpretation

Stop before fitting if split identity, row eligibility, output recording, or target leakage cannot be audited; if any non-Train row enters the upload; if codebooks depend on Dev/Test; if either class lacks a defined measurable target; or if cumulative reservations would exceed 200 CU. Stop before scoring if trace joins do not establish the recorded handoff. A complete Train fit establishes operational readiness only. A better score than a majority or persistence control supports only a bounded factual replay-forecast result on the reported schemas and coverage; it does not establish counterfactual reasoning, general service competence, policy authority, or independent action.
