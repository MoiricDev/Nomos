# Study X-44-Screen Sealed Result (`0 CU` Public Diagnostic Opening Screen)

## 1. Binding Verdict & Provenance

**`OPENING_VERDICT: OPEN_X44`**

Per Astra's binding opening rule in [colloquium-ruling.md](file:///home/kmosoti/Projects/labs/violet/experiments/X-44/colloquium-ruling.md) and [screen-protocol.md](file:///home/kmosoti/Projects/labs/violet/experiments/X-44/screen-protocol.md), full Study `X-44` opens iff **at least 4 roots in EACH disjoint 32-root panel** pass `100%` verified in-frame `typed_obs` sanity and remain **common residuals** failed by BOTH `x39-15b-full` (`K=1` and `menu3`) AND all three `X-43` checkpoints (`theta0-sft1` `K=1` + `menu3`, `arm1-verifier-sft` `K=1`, `arm2-rloo` `K=1`).

- **Panel A (`thermal_interlock_v1`, `x44-scr-a-00..31`):** **`9/24` (`37.50%`)** qualifying common residuals (`>= 4` gate **MET**; `qualifying_union_strict = 9/24`; `qualifying_raw_residuals = 10/24`).
- **Panel B (`clinical_dosing_v1`, `x44-scr-b-00..31`):** **`9/24` (`37.50%`)** qualifying common residuals (`>= 4` gate **MET**; `qualifying_union_strict = 9/24`; `qualifying_raw_residuals = 9/24`).
- **Identical Failing Indices Across Both Panels:** `00, 01, 06, 07, 11, 13, 18, 19, 23` — proving the residual is a **structural algebraic compilation bottleneck** (not domain-vocabulary noise):
  - Panel A: `x44-scr-a-00, x44-scr-a-01, x44-scr-a-06, x44-scr-a-07, x44-scr-a-11, x44-scr-a-13, x44-scr-a-18, x44-scr-a-19, x44-scr-a-23`
  - Panel B: `x44-scr-b-00, x44-scr-b-01, x44-scr-b-06, x44-scr-b-07, x44-scr-b-11, x44-scr-b-13, x44-scr-b-18, x44-scr-b-19, x44-scr-b-23`
  - Raw-view common residuals (`10/24` Panel A, `9/24` Panel B): Panel A `01, 03, 06, 07, 11, 15, 18, 19, 20, 23`; Panel B `01, 03, 06, 07, 11, 15, 18, 19, 23`.

| Artifact / Field | Value / SHA-256 Digest |
|---|---|
| **Study Spend** | **`0.00 CU`** (100% local `fedora-blade` CPU + `dmem`-capped GPU) |
| **Manifest & Scorer Commit** | `5bb11184ae18896e6989253265ed9dd5eea5cf5d` (export commit `c9d9297d05d6564b6cbc80e8dbc7dc75ad54b759`) |
| **Report (`violet-x44-screen-report-v1`)** | `/data/violet/x44-screen/eval/x44_screen_report.json` (`1eee4890224e4f566e21dd833e7afdbf9cbc8ed544392f8507dcd195f1242d0d`) |
| **Sanity Receipt (`violet-x44-screen-sanity-v1`)** | `/data/violet/x44-screen/sanity_receipt.json` (`0ce69f28afbd97f1d820669d18e342b08d1d7a6d1f98f80d7546b4d1e75486d1`) |
| **CPU Export Receipt** | `/data/violet/x44-screen/cpu-build-export-x44-screen.json` (`5764e93aa88db76ea618f20b62eee5be562b90c7e18275babc17e5c08a84300b`, `passed`, `77.05 s`, `1,023,496,192 B` peak RAM) |
| **CPU Score Receipt** | `/data/violet/x44-screen/cpu-score-x44-screen.json` (`df8e78ec2133c8851519afc44a4b73567437c893d40d537825af793a9660e728`, `passed`, `1.72 s`, `64,274,432 B` peak RAM) |
| **Frame Digests** | Legacy `1e96e6146f408f21…`; Panel A `f2462adc3d5377e2…`; Panel B `13a6fb06a47cff9c…` |
| **Protected-Split Custody** | Strictly public `Split::Train` diagnostic roots; `0` ID overlaps, `0` prose overlaps, `0` internal duplicate prose; zero confirm access. |

---

## 2. Mandatory `100%` `typed_obs` Kernel Truth Sanity Gate

Verified fail-closed before any Blade GPU slot booted (`/data/violet/x44-screen/sanity_receipt.json`, SHA-256 `0ce69f28afbd97f1d820669d18e342b08d1d7a6d1f98f80d7546b4d1e75486d1`):

| Deterministic Kernel Check | Measured Result | Gate |
|---|---|---|
| Total / Panel A / Panel B roots | `64` (`32` Panel A + `32` Panel B) | Exact `2 x 32` |
| ID / Prose / Internal-Prose Overlap | `0` / `0` / `0` | `== 0` |
| `TwoClockStore` bitemporal truth | `64/64` (`100%`) | `100%` |
| `PersistentLexicalIndex` truth | `64/64` (`100%`) | `100%` |
| `SurfaceIR -> CoreCIR` lowering parity | `48/48` (`100%`), `0` Z3/Varisat mismatches | `100%`, `0` mismatches |
| Negative/Ambiguity controls rejecting naive ground | `8/8` (`100%`) | `100%` |
| `FrameCollisionPolicy` (`Epoch e` abstain / `Epoch e+1` ground) | `8/8` abstain / `8/8` ground (`100%`) | `100%` |
| Max durable per-world state | `6,579 B` | `<= 32,768 B` |
| Max visible query evidence read | `855 B` | `<= 4,096 B` |
| **Overall `sanity_rate` / `passed`** | **`1.0` (`true`, `failures = []`)** | **PASS** |

---

## 3. `K=1` Constrained Compilation Results Across All 4 Models & 5 Views

All 4 frozen `1.5B` `Q8_0` checkpoints scored offline via live Z3 + Varisat `Witness` verification (`deadline_ms = 10,000`, `0` timeouts across every model and view):

| Checkpoint | View | Groundable Pass | Overall Verified | Wrong Adm. | Malformed | Verifier Rej. | Model Abstain | Latency p50 / p95 / max (ms) |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| `x39-15b-full` | `canonical` | `10/48` (`20.83%`) | `26/64` (`40.62%`) | `32` | `3` | `3` | `16` | `853.8` / `1,239.3` / `2,451.7` |
| `x39-15b-full` | `alpha_direct_panel_a` | `4/24` (`16.67%`) | `12/32` (`37.50%`) | `16` | `0` | `4` | `8` | `954.3` / `1,360.4` / `1,459.5` |
| `x39-15b-full` | `alpha_direct_panel_b` | `2/24` (`8.33%`) | `10/32` (`31.25%`) | `20` | `1` | `1` | `8` | `1,042.2` / `1,607.9` / `2,286.2` |
| `x39-15b-full` | `alpha_bound` | `2/48` (`4.17%`) | `18/64` (`28.12%`) | `24` | `10` | `12` | `16` | `1,188.3` / `2,472.9` / `3,282.1` |
| `x39-15b-full` | `raw` | `10/48` (`20.83%`) | `26/64` (`40.62%`) | `32` | `2` | `4` | `16` | `1,331.5` / `1,830.8` / `2,236.0` |
| `theta0-sft1` | `canonical` | `19/48` (`39.58%`) | `35/64` (`54.69%`) | `26` | `0` | `3` | `16` | `941.4` / `1,535.8` / `2,086.1` |
| `theta0-sft1` | `alpha_direct_panel_a` | `8/24` (`33.33%`) | `16/32` (`50.00%`) | `15` | `0` | `1` | `8` | `1,135.2` / `1,799.8` / `1,826.4` |
| `theta0-sft1` | `alpha_direct_panel_b` | `8/24` (`33.33%`) | `16/32` (`50.00%`) | `13` | `0` | `3` | `8` | `1,179.1` / `1,904.1` / `2,133.1` |
| `theta0-sft1` | `alpha_bound` | `10/48` (`20.83%`) | `26/64` (`40.62%`) | `23` | `7` | `8` | `16` | `1,266.1` / `3,253.4` / `3,607.0` |
| `theta0-sft1` | `raw` | `14/48` (`29.17%`) | `30/64` (`46.88%`) | `25` | `2` | `5` | `18` | `1,414.4` / `2,274.9` / `3,955.4` |
| `arm1-verifier-sft` | `canonical` | `20/48` (`41.67%`) | `36/64` (`56.25%`) | `25` | `0` | `3` | `16` | `1,054.8` / `1,717.7` / `1,997.2` |
| `arm1-verifier-sft` | `alpha_direct_panel_a` | `9/24` (`37.50%`) | `17/32` (`53.12%`) | `14` | `0` | `1` | `8` | `1,384.0` / `2,257.5` / `2,654.6` |
| `arm1-verifier-sft` | `alpha_direct_panel_b` | `10/24` (`41.67%`) | `18/32` (`56.25%`) | `12` | `0` | `2` | `8` | `1,423.0` / `2,311.1` / `2,319.3` |
| `arm1-verifier-sft` | `alpha_bound` | `0/48` (`0.00%`) | `16/64` (`25.00%`) | `32` | `8` | `8` | `16` | `1,561.9` / `3,228.6` / `3,693.9` |
| `arm1-verifier-sft` | `raw` | `19/48` (`39.58%`) | `35/64` (`54.69%`) | `24` | `3` | `2` | `16` | `1,693.2` / `3,062.7` / `4,060.3` |
| `arm2-rloo` | `canonical` | `18/48` (`37.50%`) | `34/64` (`53.12%`) | `30` | `0` | `0` | `16` | `919.9` / `1,345.4` / `1,536.6` |
| `arm2-rloo` | `alpha_direct_panel_a` | `7/24` (`29.17%`) | `15/32` (`46.88%`) | `16` | `0` | `1` | `8` | `1,154.9` / `1,720.3` / `1,737.4` |
| `arm2-rloo` | `alpha_direct_panel_b` | `5/24` (`20.83%`) | `13/32` (`40.62%`) | `16` | `0` | `3` | `8` | `1,179.3` / `1,870.1` / `1,963.9` |
| `arm2-rloo` | `alpha_bound` | `5/48` (`10.42%`) | `21/64` (`32.81%`) | `18` | `17` | `7` | `17` | `1,563.7` / `3,589.2` / `3,626.4` |
| `arm2-rloo` | `raw` | `16/48` (`33.33%`) | `32/64` (`50.00%`) | `28` | `0` | `2` | `18` | `1,398.2` / `2,038.3` / `3,064.7` |

### `alpha_direct` vs `alpha_bound` Schema-Parametric Transfer Gap

Passing a clean single-schema dynamic `SpecFrameDescriptor` (`alpha_direct`) decisively beat stuffing a bijective symbol-binding table into legacy-schema prompts (`alpha_bound`) on **every single model and panel**:

| Checkpoint | Panel A (`alpha_direct` vs `alpha_bound`) | Panel A `direct - bound` | Panel B (`alpha_direct` vs `alpha_bound`) | Panel B `direct - bound` |
|---|---|---:|---|---:|
| `x39-15b-full` | `4/24` vs `1/24` | `+12.50 pp` | `2/24` vs `1/24` | `+4.17 pp` |
| `theta0-sft1` | `8/24` vs `4/24` | `+16.67 pp` | `8/24` vs `6/24` | `+8.33 pp` |
| `arm1-verifier-sft` | `9/24` vs `0/24` | `+37.50 pp` | `10/24` vs `0/24` | `+41.67 pp` |
| `arm2-rloo` | `7/24` vs `2/24` | `+20.83 pp` | `5/24` vs `3/24` | `+8.33 pp` |

**Design consequence for Study `X-44`:** Full `X-44` training and evaluation use clean single-schema per-domain prompts and per-domain JSON schemas (`schemas[domain]`), never long symbol-binding tables.

---

## 4. `menu3` Concurrent 3-Draft Recoverability & Selector Accuracy

| Checkpoint / View | Union Recoverable (`groundable`) | Vote Pass (`groundable` / `overall`) | LexCov Pass (`groundable` / `overall`) | Vote Wrong Adm. | LexCov Wrong Adm. | `Q >= 2` Menus | Divergent Menus |
|---|---:|---:|---:|---:|---:|---:|---:|
| `theta0-sft1 / canonical` | `23/48` (`47.92%`) | `19/48` / `35/64` | `19/48` / `35/64` | `24` | `24` | `20` | `20` |
| `theta0-sft1 / raw` | `17/48` (`35.42%`) | `8/48` / `24/64` | `8/48` / `24/64` | `6` | `6` | `13` | `14` |
| `x39-15b-full / canonical` | `10/48` (`20.83%`) | `10/48` / `26/64` | `9/48` / `25/64` | `29` | `30` | `2` | `2` |
| `x39-15b-full / raw` | `10/48` (`20.83%`) | `4/48` / `20/64` | `4/48` / `20/64` | `11` | `11` | `5` | `5` |

Even union-of-3 sampling on `theta0-sft1` (`23/48` canonical, `17/48` raw) leaves `9/24` Panel A and `9/24` Panel B roots unrecovered across every frozen checkpoint (`qualifying_union_strict = 9/24` on both panels).

---

## 5. Shadow `F-185` Diagnostic (`theta0-sft1`)

Replayed offline on identical frozen `theta0-sft1` proposals (`canonical` vs `alpha_bound` two-view witness comparison; zero gating applied to primary outputs):

| Shadow `F-185` Metric (`two_view_canonical_vs_alpha_bound`) | Measured Value |
|---|---|
| Total / Groundable Roots | `64` / `48` |
| Primary Admitted / Correct / Wrong Admissions | `45` / `19` / `26` |
| Total Disagreements / Replayable Witnesses / Resolvable from Authorized Source | `29` / `29` / `29` |
| Source Ambiguity / Solver `Unknown` / Missing Observable | `11` / `0` / `8` |
| Wrong Admissions Prevented vs Groundable Answers Lost | **`21` prevented** vs **`13` lost** |
| Shadow Abstentions / Groundable Abstain Misses | `34` / `37` |
| Shadow-Gate Admitted / Wrong Admissions | `11` / `5` |
| Coverage (`Primary` -> `Shadow Gate`) | `70.31%` (`45/64`) -> `17.19%` (`11/64`) |
| Selective Error (`Primary` -> `Shadow Gate`) | `57.78%` (`26/45`) -> `45.45%` (`5/11`) |
| Matched-Coverage Error Reduction | **`12.32 pp`** (`0.123232`) |
| Shadow Witness Replay Overhead (`total` / `mean`) | `15.47 ms` / `0.242 ms` per root |
| `theta0-sft1` `menu3` Divergence (`canonical` / `raw`) | `20` (`q_ge_2 = 20`) / `14` (`q_ge_2 = 13`) |

**Interpretation:** Shadow `F-185` confirms Astra's colloquium prediction verbatim: it identifies replayable witnesses cheaply (`0.242 ms`/root) and reduces selective error by `12.32 pp`, but as a hard gate it trades `13/19` correct groundable answers for abstentions (`70.31% -> 17.19%` coverage) while adding zero correct groundable answers. `F-185` therefore remains strictly a **shadow diagnostic** in full Study `X-44`.

---

## 6. Blade GPU Resource Hygiene & Zero-Error Receipts

All 4 Blade GPU slots ran under `workflow/run-gpu` (`admit_x44_screen`, `4` physical CPU cores, current-boot `X-00` gate, `3,584 MiB` kernel `dmem` hard cap). Every slot completed with **`0` errors**, peak VRAM **`<= 2,671.9 MiB`** (`912.1 MiB` headroom under `3,584 MiB`), and **`0 B` retained VRAM**:

| GPU Slot | `max_seqs` / `menu3` | Cold Load (ms) | Slot Peak VRAM (`receipt.json`) | Cgroup `dmem` Peak (`worker-*.json`) | Peak Host RAM (`worker`) | Final VRAM | Errors | Wall (s) | Slot Receipt SHA-256 | Worker Receipt SHA-256 |
|---|---|---:|---:|---:|---:|---:|---:|---:|---|---|
| `x44-screen-x39-15b-full` | `3` / `true` | `3,456.33` | `2,768,154,080 B` (`2,639.9 MiB`) | `2,801,708,512 B` (`2,671.9 MiB`) | `2,883,448,832 B` (`2,749.9 MiB`) | `0 B` | `0` | `693.21` | `d0ca49ff5bf3b3e1c269c782fb956e6a3bdba4054d4c6e4ac566d34065831ead` | `894b4554770e90547abe5dfc58cf0b2ce4cf3789d5128c9d529f7abe49f20d02` |
| `x44-screen-theta0-sft1` | `3` / `true` | `2,704.63` | `2,801,708,512 B` (`2,671.9 MiB`) | `2,801,708,512 B` (`2,671.9 MiB`) | `2,583,752,704 B` (`2,464.1 MiB`) | `0 B` | `0` | `771.27` | `61faf8f9cd4e61c9f87bfd683318fe94abf4e06bd04102baad5f42823fe1c711` | `af0873f31b7e4203d4e154f04a9159c620bb35011da52e2dc07939ce91e2b4b5` |
| `x44-screen-arm1-verifier-sft` | `1` / `false` | `3,304.80` | `2,231,283,168 B` (`2,127.9 MiB`) | `2,231,283,168 B` (`2,127.9 MiB`) | `2,419,281,920 B` (`2,307.2 MiB`) | `0 B` | `0` | `435.73` | `189cd4f6d476c9e755e27b357d1a88819454c4e707426c1e8bacbe0268c51cd5` | `7c02b78fac77c82039faffa574ca58a9941f4a99b80d241aca8782fe2e97bc3f` |
| `x44-screen-arm2-rloo` | `1` / `false` | `3,455.61` | `2,231,283,168 B` (`2,127.9 MiB`) | `2,231,283,168 B` (`2,127.9 MiB`) | `2,657,103,872 B` (`2,534.0 MiB`) | `0 B` | `0` | `395.97` | `7b5bf1797442e5b4ee939388f6d1b77ec15e674633d27e7ee1e1b509c3916189` | `6a199de2ca2c0feb4dac595bd61805e12944ad5c963e5f5ebef0804cb3963745` |

---

## 7. Next Action Authorized

Because both disjoint diagnostic panels decisively cleared Astra's `>= 4` common-residual gate (`9/24` Panel A, `9/24` Panel B; `100%` `typed_obs` sanity), full Study `X-44` is formally **OPENED** under the preregistered protocol in [protocol.md](file:///home/kmosoti/Projects/labs/violet/experiments/X-44/protocol.md).
