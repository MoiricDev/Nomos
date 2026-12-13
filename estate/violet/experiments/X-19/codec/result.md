# X-19 · Residual concept codes for finite Rust programs

The lossless typed encoding recovered **all 720 held programs in 26 bits each**. The learned residual codec with an exact guard reached 720 in two of three fits at 30 bits. Matching it with a flat joint search also produced two perfect fits. Neither learned route passed the all-seed gate for a generation comparison. This screen isolates the codec step of the coarse-to-fine idea. [Frozen protocol](protocol.md) · [Machine-readable result](result.json) · [Next-Concept Modeling paper](https://arxiv.org/abs/2610.14162)

## Exhaustive held results

Each cell is the count of decoded programs that agreed with the corresponding original on all 81 inputs. The three values are seeds 11, 23 and 47. The deterministic control fits no codebook. Rates are the payload widths of the declared bit packing. The archive stores JSON for audit.

| Representation | Payload | Verified held programs, of 720 per seed |
| --- | ---: | ---: |
| Lossless typed tuple | 26 bits | **720** |
| Learned residual | 20 bits | 0, 3, 9 |
| Flat joint search using the same residual tables | 20 bits | 0, 3, 9 |
| Flat joint search with refitted tables | 20 bits | 0, 3, 15 |
| Exact guard and learned residual body | 24 bits | 71, 113, 88 |
| Exact guard and matched flat body | 24 bits | 125, 187, 151 |
| Learned residual | 30 bits | 120, 43, 43 |
| Flat joint search using the same residual tables | 30 bits | 144, 43, 43 |
| Flat joint search with refitted tables | 30 bits | 150, 110, 43 |
| Exact guard and learned residual body | 30 bits | 630, **720**, **720** |
| Exact guard and matched flat body | 30 bits | 693, **720**, **720** |

The independent custodian compiled 1,680 Rust originals, checked all 136,080 native outputs against separate source-derived arithmetic, verified both spellings of each equivalent, and confirmed 1,120 distinct behaviors across 560 roots. The held split contains 240 roots from six unseen slopes. Its 48 one-input roots change only the output at a corner of the 81-input grid. Predictions were decoded from codes and frozen tables, then compared to the original native outputs using the bounded grammar's exact arithmetic. The lead replay independently reconstructed all 28,272 development and held prediction rows from codewords alone.

## What preserving the guard recovered

Training thresholds ranged from −10 to 10. All 144 programs in the one-witness stratum used thresholds of magnitude 16 or 20. Every unprotected 30-bit code changed that threshold. Up to 66 of those 144 recovered behavior through other fields or finite-domain equivalences. The strongest 30-bit guarded flat fit recovered 141/144 one-witness programs on seed 11 and 144/144 on each other seed. The guarded residual version recovered 132/144 on seed 11. Guarded 30-bit codes had zero held code aliases between different original behaviors and preserved all 240 anchor–near distinctions in all seeds.

Seed 11's remaining guarded errors all involved the `m,n` coefficient block. Training contained all 36 coefficient pairs. The residual decoder could express 34 in that fit, and the fitted joint decoder could express 35. The corresponding tables reached all 36 in both other seeds. A post hoc replay replaced the two learned indices with exact three-bit coefficients and recovered every held tuple at the same width in all guarded 30-bit fits. This locates the remaining failure. A prospectively tested generation comparison would need its own held roster and total-cost accounting.

Each split was processed by a separate read-only sandbox process. Codebook fitting took 0.061 seconds. Development and held encoding took 0.028 and 0.037 seconds. The encompassing bounded worker used one physical CPU core, took 0.265 seconds and peaked at 80.3 MB. These times combine all arms and seeds. Per block the greedy encoder looks at at most 16 entries at 30 bits, while joint search considers 64 sums. No device-dependent throughput or trained generator was measured.

## Evidence and disposition

Retain the lossless tuple as the local reference. The learned arms missed the predeclared gate. A typed coarse-to-fine encoder remains a testable design because exact fields can survive the hierarchy. The tested proxy covers one bounded Rust grammar and one fit procedure. It provides no measurement of the released NCM generator.

A formatting check halted the first build. The next build passed Rust 1.100 formatting, Clippy and both unit tests. The native outputs were preserved across a custody writer failure, and the frozen prediction bytes were preserved across a scorer writer failure. Both path-shadowing errors were corrected before a result was issued. The native output and the corrected score each replayed byte for byte. Signed FabricO11y rows 2037–2044 bind the attempts, including the failures and the separate post hoc diagnostic.

The private evidence bundle retains the complete fixtures, native outputs, source projections, codebook weights, predictions, grade, diagnostic and attempt receipts. The verified archive is 913,192 bytes and hashes to `dc9003f9d9f0338b2f914e2ce4fbb6ad52eb9944412be1da189d2163f7856f79`.
