# X-32 roster custody

The preregistered video cohort has 24 cases, eight per original video in four two-case pairs. Inputs are independently prepared caption excerpts with typed claims; both arms must receive identical records. Timings and captions are evidence to review against the original audio, not proof of entailment. The roster is `/data/violet/x32-runs/verification/video-roster.jsonl` (SHA-256 `0723213c91a848d511816a7f2a20d5930ac0b3df4e88afa1e254edb47df7bb98`); shared cards are `video-cards.jsonl` (SHA-256 `7796b5cebd47588076682c88e24377362f695c1c5bcaea0c99ceb6de77606c50`); held answer criteria SHA-256 is `72447949c64aaf047f107fd27b359d9410f48740cd35b632e2fafb0248b635eb`. Exact numeric aliases deliberately make unit-bearing or differently formatted otherwise-correct answers strict-rule misses; report this limitation.

The caption and media SHA-256 values, in order, are:

- Collatz `094y1Z2wpJg`: `5fa55a2d1f7d9f22d7614e05e3fc09d8307668907242ce66d867f1cd0f509605`, `6ba8d66ae54725eb9e4a1cc31b8672c26974ef7afd5e94a34fd1dcfeb0e96b8a`.
- Stellar Engines `v3y8AIEX_dU`: `cc373ebcee586c017acc39c460fad2472f8224139347fb8788b9c41365b5017a`, `5f6e3cbe695d22232c8ad7d89d4c5119fe901ca2dcd7de28cfbbaeec3a1231e4`.
- Fourier `spUNpyF58BY`: `14bc3706f5e018b8f7119d5508e53390cabc0397fabcb5945e3a80cfdc952a3b`, `0a14bc3a32c908d70fc4ea7f8b3cc952599f4b20bec711977eb269c9987aef64`.

The coding roster is `coding-roster.jsonl` (SHA-256 `0f8f2fa76034b0d986acc6c9ab9a8f09582b925360e2923ba4c9a3e1139f686b`); private tests SHA-256 `4c2700e83f88a13d703ee58f585bd5445aaa913b609a988d5922a2d0efa8d84e`. It contains eight Rust MultiPL-E tasks, original IDs 13, 14, 16, 17, 19, 23, 29, 30, and four directed-graph/streak repairs. The frozen upstream parquet SHA-256 is `92dba15e4da4deb4dbae5e15ce1712c95ec5a63c3ead69886271470309d9d314`, revision `28441b6024e71d4a1c1c0f6bf171c935cd5a43f2`. Selection takes the first available original IDs after excluding 0–12 and the prior X-24 train/heldout identities. The upstream public tests are held from the candidate, and the custom tests are separately held; this measures their frozen test suites rather than proof of program correctness.

Independent regression and method-control criteria SHA-256 is `13b16f4cf050f16f2efcdbfda876e480c396d70abb2a04f9b7673463b97ec3b1`. Missing controls leave the gate pending.
