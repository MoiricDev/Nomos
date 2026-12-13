# H3 correction and restart qualification

This prototype processes scoped, dated bindings and turns them into action proposals in a small controlled environment. It tests a supplied fact interface. The fact projector, source authentication and open-text reasoning are separate experimental questions. [H3 design](../../reasoning-expedition/planning-and-memory.md)

## Candidate protocol

Run the Rust binary with one arm argument `flat-off`, `flat-on`, `structured-off`, `structured-on`, `timestamp`, or `guarded-timestamp`. The process reads and emits one JSON object per line on standard input and output. The flat representation retains canonical event strings in order and scans them on lookup. The structured representation indexes events by entity and relation. Both eligible histories choose the greatest effective time up to the query's requested time, then observed time, then event ID. The timestamp control derives this result from an ordered flat history and does not interpret the supersession link. All arms reject conflicting event IDs and accept exact duplicate replays without mutation.

| Operation | Request fields | Reply |
| --- | --- | --- |
| Observe | `op: "observe"`, `event: {id, observed, effective, source, entity, relation, object, supersedes?}`. Times are unsigned integers. | `{status: "applied" | "duplicate" | "rejected", reason?}` |
| Query | `op: "query"`, `query: {entity, relation, at}`, optional `action: {verb, noun?, relation?}` and `evidence: [events]`. | `{status: "ok", value, evidence_ids, action}`. Absent bindings return null. A proposed action has `{verb, target, argument, secondary?}`. Omitted noun defaults to the queried entity. An optional second lookup follows the requested relation from the first selected object. |
| Save | `op: "snapshot"` | `{status: "ok", state}` |
| Load | `op: "restore"`, the opaque `state` returned on save | `{status: "restored" | "rejected", reason?}` |

Symbol-on validates a correction's supersession link before updating state. The predecessor must already exist, the source, entity and relation must match, observed time must increase, and effective time must not move backward. The guarded timestamp control applies the same admission predicates to its flat journal and independently selects by timestamp. Its comparison tests whether admission alone accounts for selective correction. The source string is an authoritative fixture identifier supplied by the environment. A deployment needs a separately authenticated transport. The ordinary model request, answer, serialized state and optional evidence-clamp caps are 32 KiB, 8 KiB, 32 KiB and 4 KiB respectively. Save/load are harness control messages. A clamp replays the supplied evidence in a scratch store and leaves the durable store intact.

Restart reopens the pinned candidate in a new process with only the serialized store plus the tested replay requests. The mechanism fixtures check current and historical beliefs, unchanged bindings, exact restart, duplicate correction replay, and selective sham followed by authentic rescue. The environment grades the chosen action separately.

## Replay

Use the study's pinned source revision and answer-free JSONL fixture. Build in the bounded CPU worker while holding the study queue lock, then run the candidate with the supplied fixture in Bubblewrap. Keep the predictions and scorer inputs in separate directories.

```bash
flock "$queue_lock" workflow/run-cpu --receipt "$archive/build.worker.json" -- \
  env CARGO_TARGET_DIR="$archive/target" cargo +1.100.0 build --locked --offline \
  --release --manifest-path experiments/X-29/h3/Cargo.toml --bin violet-h3-memory

flock "$queue_lock" workflow/run-cpu --receipt "$archive/probe.worker.json" -- \
  python3 -B experiments/X-29/h3/probe.py "$candidate_revision" \
  "$archive/target/release/violet-h3-memory" "$public_fixture" "$archive/probe"
```

The initial candidate source is `8c8e7f1e71a0e40bbc144accb75876f5cf848bff`. A two-case developer smoke exercised the five original arms. All ten serialized state digests survived restart and duplicate replay. All arms returned the historically valid value and the corrected current action in the main case. Both off arms and the unguarded timestamp journal admitted the cross-entity correction, changing the unrelated binding. Both guarded operator arms rejected it. That pattern tests correction admission. A timestamp journal equipped with the same predicates is the control for any additional benefit from representation or execution. The later guard comparison source is `e2a03e73b552c0d2d4b39423c6030d06aa4e3c50`. [Developer smoke canonical report](#developer-smoke-receipt)

The guarded timestamp journal matched structured/on on both developer cases. Both rejected the wrong-entity event, preserved the unrelated binding, selected the authentic corrected action, and preserved their historical read and serialized state across a fresh-process restart. The stored states were 720 bytes for the guarded flat journal and 663 bytes for structured/on on this fixture. This shows a result for the admission predicate and leaves broader representation benefits open. The guarded prediction digest is `4a2c3f05fabe7f241577d2dcb126a1d3cc9aa9140b69645ed16fd6e3fda6811b`. Its FabricO11y canonical row is 1049, report `7f8ad938-ea31-5ad1-baeb-e270076ee399`.

The independently authored public development cohort uses fixture commit `a4ce5cd624bc383bf7c4b977e76aa1a4e24d2f94`. Its case and root-map SHA-256 digests are `2a0b9f0b37d58f7c42ce03e8e375d444f4646700b42082a964dacdd17bf6ab6b` and `bad2a7ee5f718b8c112a5731282b3cc9a1234f70e856a3d4bafbe91cbce3c6f7`. Ten cases represent nine roots because the misbinding and unrelated-target readings share a history.

Across the public cohort all six arms restored the exact serialized state on 60/60 trajectories. Structured/on, flat/on, and the guarded timestamp journal matched every behavioral readback on all ten cases, including clamped queries, correction admission, compound actions, and historical answers. The guarded comparison therefore supports the admission rule at this event interface. The public output SHA-256 is `51a201338e9268fe319fb9ded2eec1f6b88b490af0b6d60cf3b91773ed9c1fa0`. FabricO11y canonical row 1050 maps to report `5eb38e82-863d-5c51-8818-44003af59b43`.

An independent replay used twelve randomized cases from one synthetic family. Both enabled arms passed all twelve spoof-sensitive current-value, evidence, and simulated delivery checks, and the three unguarded arms passed none. The guarded timestamp follow-up passed all twelve associated checks, including current and historical reads, correct toy actions and delivery, observed unrelated facts, fresh-process restore, and exact duplicate status. Its independent checker compared parsed snapshot structure. The exact serialized bytes were checked separately on the public cohort. The original independent output SHA-256 is `31539ac33cea12d9c75f6c2fb99e130f72b21aa144cad07759e0d1a5b0128a5b`. The guarded independent output SHA-256 is `bad03bacb359d579cfe4df9708401aa6bb76b8dfd8b9c73d69eb4538220d48b5`. [Independent guarded scorer](https://github.com/kmosoti/violet/blob/877c4464c90a84d383b93afda909f7a186f72ba5/experiments/X-29/verification/src/bin/h3-guard-replay.rs)

## Native development interfaces

The ScienceWorld policy receives the published goal plus its latest observation and previous action. It chooses a small set of text-grounded commands and retains a short list of attempted actions. The direct control uses the same parser and action ranking without the attempted-action list. The initial look-only floor requests a fresh observation. Each policy uses the same allowed observation interface. These are development controls for connecting a controller to a native environment. They do not qualify the published H3 comparison.

The LongMemEval references consume the selected histories through all chronological pages, keeping the newest complete records within 32 KiB. After the last page they serialize state, exit, restart from those bytes, then receive the question. The recent and lexical policies return a short literal excerpt or express uncertainty. Both formats unpack into the same journal. Flat and structured wire comparisons therefore check ingestion equivalence. LongMemEval correctness requires an independently blinded rubric assessment. [Native H3 design](../../reasoning-expedition/planning-and-memory.md)

## Native memory cells

The shared memory engine exposes the same correction admission predicates to flat/on, structured/on, and the guarded timestamp reference. Native candidate source is `ec80e03d11c0e8c9859dc99892b6b7adf5439955`. ScienceWorld records room and door state from the pinned renderer. Its generic success message “The door is now open.” can refer to different doors. The controller joins that message with its previous public command and the last observed room before attaching a correction. The reversible diagnostic opens a visible closed door, restores the candidate from its saved state in a fresh process, closes that same door, and checks the following room observation. Its endpoint is separate from progress on the original simulator goal. [Pinned ScienceWorld source](https://github.com/allenai/ScienceWorld/tree/e8216d6044e8e39be9fcb185e3b2dfb602584b52)

The LongMemEval memory cells share a single text projector and a fallback excerpt reader. The projector recognizes a narrow assertion grammar for a user's current residence, name, and favorite food or color. It also handles an exact residence retraction. It retains the source turn and restores the serialized memory before receiving the question. The grammar has no reliable interpretation for reported speech, implicit changes, or questions that require facts outside those bindings. Record both grounded-slot coverage and fallback answers, then use independent judging to assess native answer correctness. [Pinned evaluator and data format](https://github.com/xiaowu0162/LongMemEval/tree/9e0b455f4ef0e2ab8f2e582289761153549043fc)

The question-only view also omits the separate query date used by the upstream reader. Consider a history with visits to Tokyo on April 9 and Oslo on April 10. The identical question “Where did I go yesterday?” requires different answers on April 10 and April 11. Preserving the visible history and question bytes leaves the intended date ambiguous in that example. The frozen development denominator retains all selected roots. A candidate-blind review can flag relative-date items whose required anchor is absent. [Upstream reader](https://github.com/xiaowu0162/LongMemEval/blob/9e0b455f4ef0e2ab8f2e582289761153549043fc/src/generation/run_generation.py#L71) An independent lexical screen flagged two of the 60 selected confirmation questions for review. The screen alone establishes no missing-date ambiguity in any specific item, and the denominator keeps all 60.

### ScienceWorld development results

Official public development variations boil 14 and find-plant 150 were each run under the four memory cells and the guarded timestamp journal. Every one of the 20 trajectories restored the byte-identical snapshot in a fresh candidate process according to the harness. All ten door-diagnostic trajectories opened and then closed the same door, and the native room observation confirmed the door was closed. In the separate 50-action goal episodes, all five arms scored 0 on boil and 25 on find-plant. None completed its assigned goal. The controller missed a successful movement acknowledgment and repeated an ambiguous move 48 times in every goal episode. The results show that the projected door correction survives restart. None of these cases separated the representations or operation arms.

The separate shared-parser latest-observation and history reference returned 0 on boil 14 and 8 on find-plant 150 in both evidence encodings. All eight episodes used the 50-action limit and none completed. The comparison SHA-256 is `69a63871014e513d093611c28cc8c68883266c31f380fa4dc3acb2ff357c1a16`.

The initial trajectory SHA-256 is `7e1c2bdf7bc12fe0b4adc68da6d4d4c38307b6a7ae9404ce857df6b9f7807a7c`. The independent trace checker verified all ten same-target open/close observations with the final native door marked closed and read the final goal scores from the action traces. Fresh-process identity was asserted by the candidate harness. Independent trace result SHA-256 is `7c79fc2c4ab700785cbac6cc02d3fc520180e247f62b4511b463b1312827fbe0`. The task inventory SHA-256 is `97bc1c1a590189c6101395cfe86773cdf4a5064fcf11e704b91a21a794257f33` and the simulator JAR SHA-256 is `e77b0fee7d68abe3ca5b12e57d86e2bfe7603f20c5200da0b0f085939faeb465`. The terminal worker used 19.53 seconds and peaked at 465,608,704 bytes. FabricO11y canonical row 1239 is report `e3b78ea9-6877-575c-b357-5f8aeb07c272`. The replay driver checks the candidate source and public-inventory membership before launching the native simulator.

The public movement-feedback repair is pinned at `bc597efb6cbfd65f90e284379dcc85c2cda760bf`. Its development panel uses the next disjoint official development variations, boil 15 and find-plant 151. Use `--fresh-development` with this revision to select those variations. Results on the two panels use different simulator variations.

The repaired policy completed all 20 trajectories with byte-identical snapshots across restart. All ten door reversals passed. The goal episodes no longer repeated the rejected movement command. All ten still used the 50-action limit and none completed; boil remained at 0 and find-plant at 25. Most remaining actions requested the current room again. The repaired trajectory SHA-256 is `3f6481cdddd5fc7a51af1122a4383e29f7e220c328bc77f291c3e3512099cdb5`. FabricO11y canonical row 1244 is report `30bd6155-dde7-5335-bca4-c2dd30d1c541`.

### LongMemEval utterance diagnostic

Two invented natural-text histories exercise correction and retraction before restart. All five arms answered “Accra” after a valid residence correction and “I do not know.” after an explicit retraction. Each arm restored the same serialized bytes it had emitted. Since the projector generated an accepted predecessor link on every correction in both histories, these runs did not distinguish correction-admission behavior. The diagnostic output SHA-256 is `32c566fbedaf11dde070ecc0398c775041c16d6abe936ac210b1d878b2f2d94a`. FabricO11y canonical row 1240 is report `1aed0aa7-9ee4-5253-b04e-22094bf69822`.

The official cleaned S development release is separate. Six admitted histories contain 2,942 chronological turns in 133 pages per arm, followed by six final questions. The same ordered content was admitted in both wire representations. The source file SHA-256 is `d6f21ea9d60a0d56f34a05b609c79c88a451d2ae03597821ea3d5a9678c3a442` and the admitted page manifest SHA-256 is `a11c7a92c4c9f33234d5388c9aa96db9d5a28beeefe96dc59178a40a342b89bc`.

### LongMemEval official development results

All five variants ingested the same 133 complete pages in order and answered all six questions after a fresh-process, byte-identical restoration. Each variant admitted zero bindings from the 2,942 source turns. All six response and evidence pairs matched across variants, including one refusal. Every response used the shared excerpt fallback. The natural-text projector therefore failed to expose the studied memory mechanism on this panel.

Across the 30 trajectories, serialized state ranged from 29,117 to 32,137 bytes. The lexical ranker scanned the retained journal and returned one evidence excerpt of at most 4 KiB. Its delivered excerpt limit did not cap the ranker's read of the stored journal. The result SHA-256 is `b3a12f2dfdff4a28d6fbc494fe3d3372a9c55184f05163a2c3a223ad53cc5460`. The terminal worker used 1.265 seconds and peaked at 25,604,096 bytes. FabricO11y canonical row 1243 is report `fc3d2f0b-48db-5c0a-85c3-9859e15a0987`. The separate blinded development judge rated all six unique local answers incorrect, yielding 0/6 for each variant. The adapted source question-type rubric used Astra-high with fixed developer instructions. All 20 judging requests were valid, twelve calibration and repeat controls passed, and the two duplicate study responses agreed. The two hosted histories ended before a final response and had no semantic judgment. The independent score SHA-256 is `1c9572923cd7dd250c940839591464b6dd961d1aea102de8e851911608f785b3`.

### Inline-state development sensitivity

The local inline-state sensitivity uses the two official public development roots selected for the hosted transport block, `root-000` and `root-001`, with 23 and 21 full pages respectively followed by one question each. It keeps all five local variants and the frozen page manifest above. The durable state limit is 4,096 bytes, including serialization overhead, and the final ranker can directly read at most that persisted state after restart. The separate 32 KiB local panel remains the reference for the original memory capacity. Use `--grounded --inline-development` to reproduce the capacity sensitivity. Hosted matching requires independently verifying what state is actually retained and visible across calls.

The inline-state run restored exact bytes on all ten trajectories. The final capsule used 1,869–3,540 bytes. Within each root, all five variants returned identical answers and evidence, with zero projected bindings. Relative to the 32 KiB local run on those same two roots, both answer strings and both evidence-ID lists changed, and one answer became an abstention. This is a capacity sensitivity without a correctness score. The candidate revision is `70243d13ffcc8ae2477464172a7c1eb812cd2177` and the prediction SHA-256 is `3999a84875b3206e57b6131945fd985cfe95e9682c14913f0a12e7d12dc576f1`. FabricO11y canonical row 1245 is report `e8a4a56e-6f45-569b-a1ad-716f381c68ee`.

### Native replay

Use the frozen candidate revision, inventory, JVM Python environment, and official simulator JAR identifiers above. Keep the native source page tree and the candidate outputs in separate directories. The task scripts launch each candidate in a fresh offline sandbox.

```bash
flock "$queue_lock" workflow/run-cpu --receipt "$archive/native-build.worker.json" -- \
  env CARGO_TARGET_DIR="$archive/target" cargo +1.100.0 build --locked --offline \
  --release --manifest-path experiments/X-29/h3/Cargo.toml \
  --bin science-grounded --bin longmem-policy

flock "$queue_lock" workflow/run-cpu --receipt "$archive/scienceworld.worker.json" -- \
  env PYTHONPATH="$scienceworld_python_path" "$scienceworld_python" -B \
  experiments/X-29/h3/science_grounded.py "$candidate_revision" \
  "$archive/target/release/science-grounded" "$simulator_jar" "$task_inventory" \
  "$archive/scienceworld"

flock "$queue_lock" workflow/run-cpu --receipt "$archive/longmem.worker.json" -- \
  python3 -B experiments/X-29/h3/longmem_run.py "$candidate_revision" \
  "$archive/target/release/longmem-policy" "$admitted_pages" "$archive/longmem" \
  --grounded
```

### Original source frames

The source-bound local driver uses the custodian's original 60 ScienceWorld variation IDs and 60 LongMemEval histories, with the same committed five-arm order for each root. The ScienceWorld candidate stays at the movement-feedback repair revision and receives only public observations. Candidate policy, binary, environment, source inventory and scoring rule are checked before running. Six traversal blocks contain ten complete paired roots each, with at most 50 submitted actions per trajectory. Progress is the native score divided by 100, with corroborated terminal failure `-100` recorded raw and mapped to zero. A completion requires the simulator's underlying goal flag and a score of 100.

The original ScienceWorld panel ran all 300 trajectories across 60 roots and 30 task templates. The five policies used identical action sequences and earned identical native progress and completion results on all 60 roots. Each policy averaged 11.15/100, completed zero goals, hit the 50-action budget on 54 episodes, and received the native −100 terminal failure sentinel on six. Each submitted 2,724 actions. The harness verified all 300 exact restarts. The aggregate summary SHA-256 is `1db9121f18a683fcaf88d7534cd806f98a910c935d32d4cf347a8dc3e92e8467`. The ordered raw trajectories SHA-256 is `4f5196b88bd5e36b412b0532c52509a37e718ce2134f6d72a962dde6002f9ce3`. An independent source-roster scorer reproduced the exact action, score and terminal traces on all 60 roots and certified the six native failure sentinels per variant. Its aggregate SHA-256 is `9605ce7437fabb0e9647941c9886f559ad5eee9fc566f01c14bd4772b78f2946`. The candidate harness records restart identity.

| ScienceWorld block | FabricO11y canonical row | Query-verified report |
| --- | ---: | --- |
| 0 | 1535 | `81134f91-6244-57ce-b394-63d80fa6ba02` |
| 1 | 1543 | `4d5cadb9-e7f8-56d8-900e-27a12a8d347f` |
| 2 | 1552 | `e8276619-8d47-5a98-99ee-23cc713933d2` |
| 3 | 1557 | `04a850bd-ef36-5d1d-bcad-7c89c2924c14` |
| 4 | 1696 | `497e2140-1222-5279-b90b-5471c9e7e5d2` |
| 5 | 1726 | `0e3380a8-0690-5660-bb7d-79a6a92ce8f8` |

The original source frame remains descriptive. The 60 ScienceWorld test variations were run by the five local policies, while the hosted controller ran the two public development episodes. The 60 LongMemEval histories have exact parity and a full-frame descriptive score from a calibrated alternate judge. The question-only input view can also omit a required date anchor.

The LongMemEval descriptive run reuses the original 32 KiB policy binary. Its trusted adapter binds the exact cleaned source, original answer-free roster, cross-encoding page admission, opaque root routing and per-root order. It records page request and update response sizes, persisted-state bytes, query request and answer bytes, and the retained journal size for fallback ranking. This policy can exceed the 4 KiB visible read limit because the entire recovered capsule is available to the ranker. Score any independently judged native answers within this descriptive scope. Keep source dates needed by the pager out of the final question-only view.

The original LongMemEval source frame had 60 roots in eight connected source-history components. Each of the five variants read all 29,848 chronological turns in 1,332 pages, restored exact serialized state in a fresh process, and answered the 60 final questions. Each variant admitted four bindings and used none for its final queries. All five returned identical answers and evidence on all 60 roots, with one abstention per variant. The fallback ranker operated over retained journals accounting for 29,491–32,588 serialized bytes per query. All 300 complete restored capsules exceeded the 4 KiB visible-read allowance. The source frame therefore establishes exact descriptive parity and a budget violation for this ranker. The calibrated, blinded Astra-high alternative judge scored each of the five policies 1/60 on this same frame. All 87 judging requests were valid, including 12 calibration controls and 15 repeated study items. The alternate semantic score SHA-256 is `d85b1c0aaddb9a2ddfb05f512a67eb6733f8f52defab47e72c555eb1285dd71c` and the strict descriptive comparison SHA-256 is `d451d93f4d601fb231e85ec8d20e184d627b549e5a37356ae4b529dc2f3f7c48`.

The full page admission SHA-256 is `318eebcd2e15b0ea10d976faab4084afa39f40eb7d6da1b4ff29e34002705770`. The policy result SHA-256 is `1088acffba45999a744968733efe5dae93ff66f0881ba3a5878b02d0e44a4c81`. FabricO11y canonical row 1531 is report `7bad5731-9860-532d-b0a5-35b35444de35`. The independent readback verified the exact output parity and all 300 retained-journal accounting values, with SHA-256 `46676b00e48bd7475526bff919db081be849b65aea2abc684aa831ae5eaedd1e`. The harness checked process restart and accounted for serialized size.

The hosted development adapter is a separately frozen subscription-only block. It reserves 44 public LongMemEval page calls and two post-reset queries, followed by at most 100 real simulator actions across two public ScienceWorld development episodes. Every call starts a fresh ephemeral session and reads at most 4 KiB of explicitly carried JSON state. Only completed and exact model-route receipts establish delivery. [Hosted launcher](hosted_native.py)

The subscription-only development block delivered 37 distinct ephemeral calls under the pinned Luna Low route and left 109 reservations unused. None of the 37 calls invoked tools. The largest request occupied 28,723 bytes. ScienceWorld boil 14 earned 73 points in 33 submitted actions and ended with no goal completion. A native `wait` advanced 10 internal iterations. Find-plant 150 ended after one action with raw score −100 and normalized progress zero. The largest serialized ScienceWorld carry was 429 bytes. The raw trajectory SHA-256 digests are `a441e3486a0d54b6e272b007c6faa8c17ec03b28abab1d56891439438e9aab2f` and `bf38a180dfe5a5f708a3610b84eede052b8077bf27ba7a31bc8e82af35db4fcf`.

Neither hosted LongMemEval chain reached its final question. One accepted its first page state at 2,324 bytes and then emitted an over-cap state of 5,412 bytes. The other emitted invalid JSON on its first page. Three page replies arrived and one satisfied the state protocol. The unused dependent pages and both final queries remained reserved. The completed hosted journal SHA-256 is `b830e875e069a12b74739ccfe28254a5cd5568c437f81412dec7158f32bb2940`.

### Developer smoke receipt

The candidate binary SHA-256 is `823af0b508b57fb63e732a10d0fc3535577c6b51217523c625c35b0d8d568b1c`. The public input and output SHA-256 digests are `b407c7c1f47de55d43b366ad492b3031bf799c3129ac7fa064765462a4524333` and `bc5979f94521e29d8f3decbaed9a2a6c0cc2001a62dee05a4a61428b3fb16216`. The terminal worker processed ten trajectories in 0.264 seconds with a 23,609,344-byte peak. The FabricO11y readback is canonical row 1048, report `4232205c-4f64-50d2-b28a-e96e262908eb`, run label `x29-h3-developer-smoke`.
