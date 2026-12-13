# Prospective GPU vision handoff

This prototype adds an opt-in vision provider at the X-30 observation boundary. The default observer keeps its current CPU path. The staged source retains the registered bytes, the full chronological projection and its audio, contact and clip artifacts. `prepare` verifies the projection and seals the ordered contact roster for a future GPU phase. The admitted GPU process would receive the bounded contact PNGs and the existing `VISION_PROMPT`.

```sh
python3 -B experiments/X-31/publisher/vision-handoff.py prepare SOURCE_ID PROJECTION REQUEST.json
python3 -B experiments/X-31/publisher/vision-handoff.py assemble PROJECTION REQUEST.json ANCHORS.json OBSERVATIONS \
  --gpu-attempt GPU_ATTEMPT --policy REVIEWED_POLICY.json --policy-sha256 REVIEWED_POLICY_SHA256
```

The GPU phase supplies a complete terminal archive and writes `evidence/vision/receipt.json` and `evidence/vision/predictions.jsonl`. The receipt schema is `x31-publisher-vision-receipt-v1`. It binds the registered source, projection and request hashes, exact ordered IDs and requested and admitted counts, the full X-30 vision checkpoint pin map, runtime hash, selected method, batch size and prediction hash. The worker record identifies the reviewed production scope and the qualified device's memory accounting. The terminal file inventory binds the launch, worker, command streams and evidence. Each prediction preserves its contact and prompt hashes, generated token IDs, decoded text, device, method, batch size and timing.

The reviewed policy schema is `x31-publisher-vision-policy-v1`. It supplies `worker_profile`, `runtime_sha256`, `method` and `batch_size`. Use a reviewed policy content hash. The attachment checks every terminal artifact and validates the GPU rows against the exact projection roster. The CPU observation archive records the hashes of the supplied GPU terminal, worker, receipt and predictions, using the same report fields and projection clock as the original observation path. SONAR, V-JEPA and journal integration use their established entry points.

For whole-phase CPU fallback, run `assemble` in a fresh attempt against the same `PROJECTION`, `REQUEST.json` and `ANCHORS.json` with the GPU arguments omitted. The original CPU vision provider handles the entire roster. The GPU attempt remains in its original archive for diagnosis. Production worker admission, budget-accounted dispatch and pilot qualification are separate from this interface.

For the reviewed three-phase path, run `dispatch-vision.sh X31_RUN_ROOT VIOLET_WORLD REVIEWED_POLICY_SHA256` from the integrated Violet checkout. The approved `reviewed-gpu` marker and exact qualifying pilot row select the prospective path. The fixed film order is MIT, Kurzgesagt, 3Blue1Brown and Veritasium. Each film retains `project-01`, `vision-01` and `observe-01` attempts.

The project attempt seals the full projection at `evidence/projection/` and its input roster at `evidence/vision-request.json`. `vision-handoff.py plan` checks that project archive and the GPU terminal artifacts before creating the original observation attempt. The plan records the selected backend and the evidence hashes or the reason for whole-phase CPU fallback. An attempt with unresolved terminal state stays pending for reconciliation. The observation archive copies the plan and presents the established output layout to the case runner. The same archive-wide worker lock and cumulative budget cover every phase.
