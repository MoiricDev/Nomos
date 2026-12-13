# X-52 donor calibration

One Colab L4 VM encoded 117 recorded action turns from 32 ABCD Train dialogues and fit two small predictors on its CPU. The predictors shared their action-history inputs and fixed 64-dimensional targets. One also read the encoded dialogue. The longer target used the 115 complete three-turn observation windows. Each arm ran for two epochs. The pilot used the publisher’s first 32 Train dialogues to verify the data path and checkpoint format.

Both checkpoints matched the hashes printed by the trainer. An independent check reconstructed the 117 rows from the original donor data and verified their training split membership. Colab released the runtime and reported zero active assignments and zero current usage. The attempt reserved 1.00 CU and the immediate balance delta was 0.000 CU. Final per-run billing was unavailable.

The G15 ran both checkpoints with CUDA hidden on eight observed prefixes from the same training sample. The encoder ran in context-only mode. It took 3.09 seconds total from process invocation to completion, with 1,143,964 KiB peak process RSS. Each predictor returned eight finite forecasts with two 64-dimensional output vectors per forecast. The encode time covers eight contexts and process startup. Turn latency, action success, and held-out correctness remain unmeasured.

[Calibration receipt](calibration.json) · [Evaluation protocol](protocol.md)
