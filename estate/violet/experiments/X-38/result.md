# Study X-38: Subsecond (250-500 ms) Leonardo-R Solver-Policy Reopen

- **Git HEAD**: `aa7f5c2a7f52bb7c6c6d85fc12a987b569484510`
- **Primary warm deadlines**: `250 ms` and `500 ms` (curve: `100 / 250 / 500 / 2,000 ms`, 2 interleaved blocks, `--physical-cores 4`)
- **Pre-confirm nomination**: `R-linear` (frozen `2026-11-24T23:40:44Z` before `confirm`, weights SHA-256 `3a6845f80fb90beb7fbb66850f4a08cccbe1609966851bd37b2d27ca4042fa0c`)
- **Gate verdict**: **`PROMOTE_DETERMINISTIC_H_BCP_NEGATIVE_LEARNED`** — Deterministic H-bcp passed soundness (0 regressions) and overhead (p95=0.255 ms) and cleared >=+0.05 over best non-BCP baseline, while nominated learned R-linear did not materially exceed H-bcp.
- **result.json SHA-256**: `fffe0065dbcc8148139eb02633ee00c1b85b2ca725b697db0650aa6cfb26f8a5`

## Training Split (`train`, N = 128)

- Cohort SHA-256: `4b59684011b97d8c1f46b45fb738b7c0866487c18ae68fc1e5162e786ed1dba1`
- Label cutoff: `1000 ms`, pairwise ranking pairs: `579`, soundness regressions: `0`
- `R-linear` weights SHA-256: `3a6845f80fb90beb7fbb66850f4a08cccbe1609966851bd37b2d27ca4042fa0c`
- `R-gnn-mlp` weights SHA-256: `4f4a51810a10438eefb2d10e1fed5dc30cf405d6a226319f01320159ccbf2578`

## Cohort `dev` (N = 64)

- Cohort SHA-256: `0d792c43eb2f9ca394ad9fb7aa7a3ec9745dddfee09a021ea9f0736e2e4b1e30`
- Cold start: `1.81 ms` | Block 1: `124875.5 ms` | Block 2: `124788.5 ms` | `block_flips@250`: `0` | `block_flips@500`: `0`
- Soundness: `total=1664`, `certified_sat=1247`, `certified_unsat=416`, `unknown=1`, `refuted=0`, `errors=0`, `cross_arm_conflicts=0`

### Certified Completion Curve & Selector Overhead

| Arm | 100 ms | 250 ms (Primary) | 500 ms (Primary) | 2,000 ms | Overhead Mean (ms) | Overhead p95 (ms) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| B0-cdcl | 0.6719 | 0.8281 | 0.9062 | 1.0000 | 0.0000 | 0.0000 |
| B0-reduced | 0.7500 | 0.8594 | 0.8750 | 1.0000 | 0.0000 | 0.0000 |
| H-cheap | 0.6719 | 0.8750 | 0.8750 | 1.0000 | 0.0001 | 0.0001 |
| H-bcp | 0.7422 | 0.9375 | 0.9375 | 1.0000 | 0.1286 | 0.2352 |
| R-linear | 0.9219 | 1.0000 | 1.0000 | 1.0000 | 0.1292 | 0.2381 |
| R-gnn-mlp | 0.9219 | 1.0000 | 1.0000 | 1.0000 | 0.1351 | 0.2595 |
| R-sham | 0.5781 | 0.8594 | 0.8594 | 1.0000 | 0.1301 | 0.2298 |
| Oracle-menu | 0.9219 | 1.0000 | 1.0000 | 1.0000 | 0.1322 | 0.2482 |

### Per-Stratum Breakdown (250 ms / 500 ms)

| Stratum | Deadline | B0-cdcl | B0-reduced | H-cheap | H-bcp | R-linear | R-gnn-mlp | R-sham | Oracle-menu |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `checked_unsat` | 250 ms | 1.0000 | 1.0000 | 1.0000 | 1.0000 | 1.0000 | 1.0000 | 1.0000 | 1.0000 |
| `forced_chain` | 250 ms | 1.0000 | 1.0000 | 1.0000 | 1.0000 | 1.0000 | 1.0000 | 1.0000 | 1.0000 |
| `phase_transition_hard` | 250 ms | 0.6562 | 0.7188 | 0.7500 | 0.8750 | 1.0000 | 1.0000 | 0.7188 | 1.0000 |
| `checked_unsat` | 500 ms | 1.0000 | 1.0000 | 1.0000 | 1.0000 | 1.0000 | 1.0000 | 1.0000 | 1.0000 |
| `forced_chain` | 500 ms | 1.0000 | 1.0000 | 1.0000 | 1.0000 | 1.0000 | 1.0000 | 1.0000 | 1.0000 |
| `phase_transition_hard` | 500 ms | 0.8125 | 0.7500 | 0.7500 | 0.8750 | 1.0000 | 1.0000 | 0.7188 | 1.0000 |

### Paired Comparisons (N = 64 Clusters, 10,000 Bootstrap Resamples, Exact One-Sided Sign Test)

| Deadline | Candidate | Baseline | Delta | 95% Bootstrap CI | Pos / Neg / Tie | Sign-Test p (1-sided) |
| ---: | --- | --- | ---: | --- | --- | ---: |
| 250 ms | R-gnn-mlp | H-cheap | +0.1250 | [+0.0469, +0.2188] | 8 / 0 / 56 | 0.003906 |
| 250 ms | R-gnn-mlp | B0-cdcl | +0.1719 | [+0.0781, +0.2656] | 11 / 0 / 53 | 0.000488 |
| 250 ms | R-gnn-mlp | B0-reduced | +0.1406 | [+0.0625, +0.2344] | 9 / 0 / 55 | 0.001953 |
| 250 ms | R-gnn-mlp | R-sham | +0.1406 | [+0.0625, +0.2344] | 9 / 0 / 55 | 0.001953 |
| 250 ms | R-gnn-mlp | H-bcp | +0.0625 | [+0.0156, +0.1250] | 4 / 0 / 60 | 0.062500 |
| 250 ms | R-linear | H-cheap | +0.1250 | [+0.0469, +0.2031] | 8 / 0 / 56 | 0.003906 |
| 250 ms | R-linear | B0-cdcl | +0.1719 | [+0.0938, +0.2656] | 11 / 0 / 53 | 0.000488 |
| 250 ms | R-linear | B0-reduced | +0.1406 | [+0.0625, +0.2344] | 9 / 0 / 55 | 0.001953 |
| 250 ms | R-linear | R-sham | +0.1406 | [+0.0625, +0.2344] | 9 / 0 / 55 | 0.001953 |
| 250 ms | R-linear | H-bcp | +0.0625 | [+0.0156, +0.1250] | 4 / 0 / 60 | 0.062500 |
| 250 ms | H-bcp | H-cheap | +0.0625 | [+0.0000, +0.1406] | 5 / 1 / 58 | 0.109375 |
| 250 ms | H-bcp | B0-cdcl | +0.1094 | [+0.0000, +0.2188] | 10 / 3 / 51 | 0.046143 |
| 250 ms | H-bcp | B0-reduced | +0.0781 | [-0.0156, +0.1719] | 7 / 2 / 55 | 0.089844 |
| 250 ms | H-bcp | R-sham | +0.0781 | [+0.0000, +0.1562] | 6 / 1 / 57 | 0.062500 |
| 500 ms | R-gnn-mlp | B0-cdcl | +0.0938 | [+0.0312, +0.1719] | 6 / 0 / 58 | 0.015625 |
| 500 ms | R-gnn-mlp | B0-reduced | +0.1250 | [+0.0469, +0.2188] | 8 / 0 / 56 | 0.003906 |
| 500 ms | R-gnn-mlp | H-cheap | +0.1250 | [+0.0469, +0.2031] | 8 / 0 / 56 | 0.003906 |
| 500 ms | R-gnn-mlp | R-sham | +0.1406 | [+0.0625, +0.2344] | 9 / 0 / 55 | 0.001953 |
| 500 ms | R-gnn-mlp | H-bcp | +0.0625 | [+0.0156, +0.1250] | 4 / 0 / 60 | 0.062500 |
| 500 ms | R-linear | B0-cdcl | +0.0938 | [+0.0312, +0.1719] | 6 / 0 / 58 | 0.015625 |
| 500 ms | R-linear | B0-reduced | +0.1250 | [+0.0469, +0.2188] | 8 / 0 / 56 | 0.003906 |
| 500 ms | R-linear | H-cheap | +0.1250 | [+0.0469, +0.2031] | 8 / 0 / 56 | 0.003906 |
| 500 ms | R-linear | R-sham | +0.1406 | [+0.0625, +0.2344] | 9 / 0 / 55 | 0.001953 |
| 500 ms | R-linear | H-bcp | +0.0625 | [+0.0156, +0.1250] | 4 / 0 / 60 | 0.062500 |
| 500 ms | H-bcp | B0-cdcl | +0.0312 | [-0.0469, +0.1250] | 5 / 3 / 56 | 0.363281 |
| 500 ms | H-bcp | B0-reduced | +0.0625 | [-0.0156, +0.1562] | 6 / 2 / 56 | 0.144531 |
| 500 ms | H-bcp | H-cheap | +0.0625 | [+0.0000, +0.1406] | 5 / 1 / 58 | 0.109375 |
| 500 ms | H-bcp | R-sham | +0.0781 | [+0.0000, +0.1562] | 6 / 1 / 57 | 0.062500 |

## Cohort `confirm` (N = 64)

- Cohort SHA-256: `194cac997436b67e750367b90ae6d9e7e149ff5b796cbf7ee4dd9f3eee684600`
- Cold start: `1.99 ms` | Block 1: `135032.8 ms` | Block 2: `135045.6 ms` | `block_flips@250`: `3` | `block_flips@500`: `0`
- Soundness: `total=1664`, `certified_sat=1244`, `certified_unsat=416`, `unknown=4`, `refuted=0`, `errors=0`, `cross_arm_conflicts=0`

### Certified Completion Curve & Selector Overhead

| Arm | 100 ms | 250 ms (Primary) | 500 ms (Primary) | 2,000 ms | Overhead Mean (ms) | Overhead p95 (ms) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| B0-cdcl | 0.7500 | 0.8203 | 0.8906 | 0.9844 | 0.0000 | 0.0000 |
| B0-reduced | 0.6875 | 0.8750 | 0.8906 | 1.0000 | 0.0000 | 0.0000 |
| H-cheap | 0.6719 | 0.8750 | 0.8750 | 1.0000 | 0.0001 | 0.0004 |
| H-bcp | 0.7969 | 0.9688 | 0.9688 | 1.0000 | 0.1366 | 0.2548 |
| R-linear | 0.9219 | 1.0000 | 1.0000 | 1.0000 | 0.1385 | 0.2574 |
| R-gnn-mlp | 0.9219 | 1.0000 | 1.0000 | 1.0000 | 0.1392 | 0.2474 |
| R-sham | 0.5781 | 0.8594 | 0.8594 | 1.0000 | 0.1385 | 0.2725 |
| Oracle-menu | 0.9219 | 1.0000 | 1.0000 | 1.0000 | 0.1379 | 0.2515 |

### Per-Stratum Breakdown (250 ms / 500 ms)

| Stratum | Deadline | B0-cdcl | B0-reduced | H-cheap | H-bcp | R-linear | R-gnn-mlp | R-sham | Oracle-menu |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `checked_unsat` | 250 ms | 1.0000 | 1.0000 | 1.0000 | 1.0000 | 1.0000 | 1.0000 | 1.0000 | 1.0000 |
| `forced_chain` | 250 ms | 1.0000 | 1.0000 | 1.0000 | 1.0000 | 1.0000 | 1.0000 | 1.0000 | 1.0000 |
| `phase_transition_hard` | 250 ms | 0.6406 | 0.7500 | 0.7500 | 0.9375 | 1.0000 | 1.0000 | 0.7188 | 1.0000 |
| `checked_unsat` | 500 ms | 1.0000 | 1.0000 | 1.0000 | 1.0000 | 1.0000 | 1.0000 | 1.0000 | 1.0000 |
| `forced_chain` | 500 ms | 1.0000 | 1.0000 | 1.0000 | 1.0000 | 1.0000 | 1.0000 | 1.0000 | 1.0000 |
| `phase_transition_hard` | 500 ms | 0.7812 | 0.7812 | 0.7500 | 0.9375 | 1.0000 | 1.0000 | 0.7188 | 1.0000 |

### Paired Comparisons (N = 64 Clusters, 10,000 Bootstrap Resamples, Exact One-Sided Sign Test)

| Deadline | Candidate | Baseline | Delta | 95% Bootstrap CI | Pos / Neg / Tie | Sign-Test p (1-sided) |
| ---: | --- | --- | ---: | --- | --- | ---: |
| 250 ms | R-gnn-mlp | H-cheap | +0.1250 | [+0.0469, +0.2031] | 8 / 0 / 56 | 0.003906 |
| 250 ms | R-gnn-mlp | B0-cdcl | +0.1797 | [+0.0938, +0.2734] | 12 / 0 / 52 | 0.000244 |
| 250 ms | R-gnn-mlp | B0-reduced | +0.1250 | [+0.0547, +0.2109] | 9 / 0 / 55 | 0.001953 |
| 250 ms | R-gnn-mlp | R-sham | +0.1406 | [+0.0625, +0.2344] | 9 / 0 / 55 | 0.001953 |
| 250 ms | R-gnn-mlp | H-bcp | +0.0312 | [+0.0000, +0.0781] | 2 / 0 / 62 | 0.250000 |
| 250 ms | R-linear | H-cheap | +0.1250 | [+0.0469, +0.2031] | 8 / 0 / 56 | 0.003906 |
| 250 ms | R-linear | B0-cdcl | +0.1797 | [+0.0938, +0.2734] | 12 / 0 / 52 | 0.000244 |
| 250 ms | R-linear | B0-reduced | +0.1250 | [+0.0547, +0.2109] | 9 / 0 / 55 | 0.001953 |
| 250 ms | R-linear | R-sham | +0.1406 | [+0.0625, +0.2344] | 9 / 0 / 55 | 0.001953 |
| 250 ms | R-linear | H-bcp | +0.0312 | [+0.0000, +0.0781] | 2 / 0 / 62 | 0.250000 |
| 250 ms | H-bcp | H-cheap | +0.0938 | [+0.0156, +0.1719] | 7 / 1 / 56 | 0.035156 |
| 250 ms | H-bcp | B0-cdcl | +0.1484 | [+0.0469, +0.2578] | 12 / 2 / 50 | 0.006470 |
| 250 ms | H-bcp | B0-reduced | +0.0938 | [+0.0156, +0.1797] | 8 / 1 / 55 | 0.019531 |
| 250 ms | H-bcp | R-sham | +0.1094 | [+0.0312, +0.2031] | 8 / 1 / 55 | 0.019531 |
| 500 ms | R-gnn-mlp | B0-reduced | +0.1094 | [+0.0312, +0.1875] | 7 / 0 / 57 | 0.007812 |
| 500 ms | R-gnn-mlp | B0-cdcl | +0.1094 | [+0.0469, +0.1875] | 7 / 0 / 57 | 0.007812 |
| 500 ms | R-gnn-mlp | H-cheap | +0.1250 | [+0.0469, +0.2031] | 8 / 0 / 56 | 0.003906 |
| 500 ms | R-gnn-mlp | R-sham | +0.1406 | [+0.0625, +0.2344] | 9 / 0 / 55 | 0.001953 |
| 500 ms | R-gnn-mlp | H-bcp | +0.0312 | [+0.0000, +0.0781] | 2 / 0 / 62 | 0.250000 |
| 500 ms | R-linear | B0-reduced | +0.1094 | [+0.0469, +0.1875] | 7 / 0 / 57 | 0.007812 |
| 500 ms | R-linear | B0-cdcl | +0.1094 | [+0.0312, +0.1875] | 7 / 0 / 57 | 0.007812 |
| 500 ms | R-linear | H-cheap | +0.1250 | [+0.0469, +0.2031] | 8 / 0 / 56 | 0.003906 |
| 500 ms | R-linear | R-sham | +0.1406 | [+0.0625, +0.2344] | 9 / 0 / 55 | 0.001953 |
| 500 ms | R-linear | H-bcp | +0.0312 | [+0.0000, +0.0781] | 2 / 0 / 62 | 0.250000 |
| 500 ms | H-bcp | B0-reduced | +0.0781 | [+0.0000, +0.1562] | 6 / 1 / 57 | 0.062500 |
| 500 ms | H-bcp | B0-cdcl | +0.0781 | [-0.0156, +0.1719] | 7 / 2 / 55 | 0.089844 |
| 500 ms | H-bcp | H-cheap | +0.0938 | [+0.0156, +0.1875] | 7 / 1 / 56 | 0.035156 |
| 500 ms | H-bcp | R-sham | +0.1094 | [+0.0312, +0.2031] | 8 / 1 / 55 | 0.019531 |

## Worker Receipts & Provenance

| Stage | Status | Started (UTC) | Finished (UTC) | Path | SHA-256 |
| --- | --- | --- | --- | --- | --- |
| `train` | `passed` | `2026-11-24T23:34:39+00:00` | `2026-11-24T23:36:26+00:00` | `/data/violet/x38-runs/x38-train-worker.json` | `c08e3f90f87cf8d867c51a9e15a64a6ff8f12c5c12c0aed7d1a7bc6221fd6d65` |
| `eval-dev` | `passed` | `2026-11-24T23:36:34+00:00` | `2026-11-24T23:40:44+00:00` | `/data/violet/x38-runs/x38-dev-worker.json` | `c82a444414e5191badde5dc734732d3465ed62dff1e41617247e0ecabd9dc87e` |
| `eval-confirm` | `passed` | `2026-11-24T23:42:12+00:00` | `2026-11-24T23:46:43+00:00` | `/data/violet/x38-runs/x38-confirm-worker.json` | `0f9aa5c4940d3967dfed9280cac90ed0235fe33cb4fbdea95357d2f74e85b93d` |
