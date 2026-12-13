# Independent DiT and JiT readback

The verifier reproduced all 64 per-image losses, eight arm means and 12 paired direction counts from read-only predictions and targets on eight Imagenette inputs. It used a compensated scalar sum of squared differences, independently of the native scorer's NumPy reduction. It matched the released-result JSON summaries against those independent values and the retained artifact hashes. The maximum absolute loss discrepancy was `2.22e-16` for DiT and `5.55e-17` for JiT. The readback performed no model inference. [Verifier source](check.py) · [Frozen native protocol](../image-diffusion/protocol.md)

| Native prediction space | Correct-label MSE | Wrong-label MSE | Unconditioned MSE | Simple-control MSE |
|---|---:|---:|---:|---:|
| DiT epsilon | 0.0371305322 | 0.0381615701 | 0.0379401546 | 0.9972545360 |
| JiT clean pixels | 0.0156034383 | 0.0156899725 | 0.0156438878 | 0.3244130187 |

| Paired comparison | DiT rows with lower loss in first arm | JiT rows with lower loss in first arm |
|---|---:|---:|
| Correct, wrong | 6/8 | 7/8 |
| Correct, unconditioned | 6/8 | 7/8 |
| Correct, simple | 8/8 | 8/8 |
| Wrong, unconditioned | 4/8 | 3/8 |
| Wrong, simple | 8/8 | 8/8 |
| Unconditioned, simple | 8/8 | 8/8 |

There were no ties. Each native label arm beat its own simple control on every image. The correct label improved on the two alternative labels in most pairs in both models. These are within-model results at one fixed noise level and one seeded corruption per image. Raw losses use different prediction spaces. The panel provides no full-sampler quality metric, and checkpoint exposure to the selected images is unknown.

The checker verified all public asset sizes and SHA-256 pins, JiT's archived release CRC32, and exact lexical JPEG selection and class mapping. It regenerated all eight DiT noise targets from the recorded seed rule. It independently decoded and cropped all eight JiT clean targets and rebuilt their corrupted inputs from the seeded noise and frozen targets. It checked the shapes, float32 representation and finiteness of every input, target and prediction. The candidate runner mounts the frozen input but omits the target mount. DiT's latent encoder was not invoked during this readback.

JiT completed with the released compiled execution path. Two earlier launches produced empty output directories, one at username-based Torch cache initialization and one at the native C++ compiler helper lookup. The verifier matched their terminal receipts and logs, validated the released JiT module bytes and their five CPU device-placement edits, and reconstructed both preceding runner hashes by removing the added compiler environment and cache username from the accepted runner. The optional eager run was not invoked.

## Receipts

- The independent worker exited 0 in 18.136 seconds on two physical CPU cores, with 1,296,125,952 bytes peak memory and empty stderr. Verifier revision `caafd1562437de129827f195af92b02a760eec21`. Verifier source SHA-256 `5cbb9a93bf40c465065f021d506650107fb85aa030b01025345956b18db0abf1`.
- Native result Fabric canonical rows are DiT `1513` and JiT `1735`. Independent verification is signed and query-visible at canonical row `1743`, report ID `b357b8c9-7c4c-5911-aef6-758875ba3c64`. Exact canonical payload SHA-256 `d219c0c4e471e9c95ed2e6b2e157953cfc124852d1ee513fc833782d6c4e0682`. The complete result and receipt digests are bound into that payload. The default local reporting route returned pending custody before successful reporting to the signed campaign.
- The immutable readback and worker receipt are in `/data/violet/x29-runs/image-diffusion/verification`. Readback SHA-256 `db663c99c9a8aaaec1946abe8c79009b00958d0fbb4ff9312d959290f53d7229`. Worker receipt SHA-256 `8652ff898269b534be141d0d39295c6fc880cf1fe48970c34d720854153873e4`. Signed reporter receipt SHA-256 `9dd0a19e8ede8a0a69f5fe074d05afaf0e9661ad13d1c9101a2dfa0e57249499`.
