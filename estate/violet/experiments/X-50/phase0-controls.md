# X-50 Phase 0 controls and custody

The candidate-only export contains six diagnostic scenarios (22 turns), 32 new Dev episodes (104 turns), and all 48 SansIO-Bench-48 tasks. The exports contain prompts, prior visible messages, and wrong-episode donor prompts. The graders receive frozen predictions separately. The Dev fixtures cover explicit recall, correction, prose transfer, and missing premises with eight episodes per stratum. Typed recall measures exact constraint handling. The prose stratum tests recall with a shared visible transcript and a swapped latent state.

## Local run artifacts

| Artifact | SHA-256 |
| --- | --- |
| Approved Phase 0 plan | `174fbabfe46737e7edec913c04213ccda725265b2da5be1fcba30a4381cc0049` |
| BARB `fixtures/real_conversations_v1.json` | `acbb0d881a207a7245493bb1fc01a3b1ab06071d1e0952d6e9f4131741fadebf` |
| X-46 SansIO candidate export | `845958b7698383ccced4fa852181b9b6801a2cd34c7284834e195d69ecacb421` |
| `/data/violet/x50-runs/candidates-v1.json` | `30573e732ecb1ddf8d9c92fc83362dbdbf5205ce88cfd05ae6ad9732eb0f3945` |
| `/data/violet/x50-runs/calibration-input-v1.json` | `121f0cdd43072727725d104077f3021c9fecacbab7f47006a5c674ca3b154fe6` |
| X-47 v5 checkpoint weights | `802b7555eb05af2f28f2e8aba390d520867447c888815c5360db04ec2aed24c1` |
| C0b Qwen2.5-Coder-1.5B Q4_K_M GGUF | `cc324af070c2ecbfd324a30884d2f951a7ff756aba85cb811a6ec436933bb046` |
| C0b Qwen tokenizer | `c0382117ea329cdf097041132f6d735924b697924d6f6fc3945713e96ce87539` |
| C0b mistral.rs binary | `9452703109416f422c1bf99bf7ae3d51200445f868801ec8c5b59e5cadd34172` |

## Run and scoring contract

`leonardo-flywheel x50 stage` validates the two source digests and exports candidate and calibration files. Each scoring arm consumes identical scenario turns, system instructions, and visible assistant acknowledgements. The manifest records source revisions, binary/weight/tokenizer hashes, any auxiliary model files, verifier, prompt files, seed, maximum completion tokens, and maximum tool calls. Calibration runs in a warmed k=32 process on 13 disjoint turns spanning ordinary responses, recurrence with prior state, Rust verification, and H46a verification. The `freeze` command takes the ceiling in milliseconds of the nearest-rank p95 calibration time and binds the result to the manifest, calibration receipt, and candidate digests.

`run` executes one arm per GPU slot. C0a uses the pinned v5 checkpoint and legacy chat. C0b uses the staged Q4_K_M model with BARB's stateless, no-model proposal menu and the same Metron process boundary. It uses zero JEPA steps. The k=1 search and k=32 arms share everything in the manifest except their per-turn deliberation mode. The harness starts the deadline before the full turn and charges candidate selection, verification, and rendering. A late, missing, or over-budget result fails its turn. The other turns in an interrupted episode fail if the causal state is unavailable.

The wrong-episode variants load the frozen donor state and substitute both tensors, workspace only, or Titans only at the final Dev turn. The donor state's visible transcript is absent from the scored turn. Zero applies to the last turn, or the only turn on a single-turn task. Grade sheets bind frozen prediction bytes and the retained rubric by SHA-256. Dev passes require every turn in an episode to pass. SansIO scores use individual tasks. Diagnostic turns have descriptive statistics. The report includes stratum counts, paired rates and effects, and percentile intervals from 10,000 deterministic paired bootstrap samples. The report supports descriptive comparison within this cohort.

## Custody and qualification

The public overlap probe found zero exact matches for the fixed-domain 96-turn smoke shard (`35f95258ef85e9ac6586c8529f3918b8ce2ae2d5f05535c74cbf29c2b9ed3254`) against 22 diagnostic turns, 32 Dev episodes and donors, 48 SansIO prompts, 396 ARC-AGI-1 and 116 ARC-AGI-2 challenge IDs and grids, and 2,158 HLE candidate questions. The local probe receipt is `/data/violet/x50-runs/public-overlap-probe-v1.json` (`cc787ae158fbe14370d84318b6519f4e5b903830a13392e0432f327142c3723d`). The probe covers exact normalized texts and ARC challenges. Held X-17, Custodian1024, stateful confirmation, grader-only ARC material, HLE canaries, and subsequence matching require their own custody checks.

The host has staged ARC and HLE trees and the earlier X-46b attestation. X-50 custody requires a fresh zero-overlap audit for the production Train shard and all registered references, including X-50's own independently staged stateful confirmation cohort. X-48 runs downstream. The staged Dev fixtures have distinct episode IDs and a disjoint calibration cohort. The fresh audit checks these fixtures against the production Train shard.

Custodian1024 remains sealed and unscored. Its later comparison family has seven tests, one per named comparator B0 through B6, in one Holm adjustment. The historical six-way wording in X-47 remains part of that study's record. The X-50 Dev and SansIO results are descriptive until a separate preregistration names the margin and comparison family for the intended inference.
