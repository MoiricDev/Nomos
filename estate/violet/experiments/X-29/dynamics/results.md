# X-29 native dynamics results

The public development runs used four physical cores of an Intel Core i7-10750H, CPU-only Torch, fixed inputs, offline candidate execution, and independently scored frozen outputs. Elapsed time is the worker command time, including runtime initialization and checkpoint loading. Each result applies to its pinned checkpoint, tokenizer, and cohort. Training exposure remains unknown.

## Recurrent language checkpoints

The control computes the prefix, discards its state, and starts the same suffix from reset. Full execution retains the entire prefix and suffix in one call. Exact next-token counts and target negative log likelihood are in carry, reset, full order. The parity threshold is a maximum logit difference of 0.001 and complete top-token agreement for carry versus full.

| Published checkpoint | Cases | Exact next tokens | Mean target NLL | Lower NLL with carry | Carry/full top-token agreement and maximum logit gap | Native time |
|---|---:|---|---|---:|---|---:|
| [RWKV-4 Pile 169M](https://huggingface.co/RWKV/rwkv-4-169m-pile/tree/46bdc280eb97b6141d5d51a935e0c4870ecaefcc) | 8 | 5, 3, 5 | 1.955853, 2.744342, 1.955853 | 6/8 | 8/8, 1.1444e-5 | 6.970 s |
| [RWKV-7 Goose World 0.1B v2.8](https://huggingface.co/RWKV/RWKV7-Goose-World-PTH/tree/e91868890ca0e97ffdda999e8a2e4fa8f0cfed30) | 8 | 3, 3, 3 | 3.119663, 3.463767, 3.119662 | 6/8 | 8/8, 3.8147e-5 | 7.806 s |
| [RWKV-7 G1l 1.5B](https://huggingface.co/RWKV/RWKV7-G1l-1.5B-20261031/tree/5a3308bf1f3523b669c2f6121925019150ea5651) | 4 | 2, 1, 2 | 0.796170, 4.414596, 0.796171 | 4/4 | 4/4, 5.3406e-5 | 12.878 s |
| [xLSTM mLSTM 164.11M](https://huggingface.co/NX-AI/xlstm_scaling_laws/tree/2ce74c14add515517ae6a32d3ae80cc766f62c03/mlstm_v1--tokenparam--ctx-8192--params-164.11M--tokens-3.67B--id-i5dhe6am) | 8 | 2, 1, 2 | 3.740291, 3.992336, 3.740291 | 5/8 | 8/8, 6.6757e-6 | 17.003 s |
| [Mamba-2 130M, short check](https://huggingface.co/state-spaces/mamba2-130m/tree/3a5aea0c25d0fb43cc360e2c2aac82c26e3eed49) | 2 | 2, 1, 2 | 1.388985, 2.712042, 1.388988 | 2/2 | 2/2, 1.7166e-4 | 74.595 s |

All five checkpoints pass the registered CPU parity bound. Each retains useful prefix information by the target NLL rule on its public WikiText-2 raw test articles. The Goose 0.1B case has equal top-1 accuracy after reset. The cohorts depend on their tokenizers, and G1 and the short Mamba-2 check use smaller workloads. Mamba-2 completed both 16+8-token units under the original 180-second CPU cap. Its separate eight-unit, 96-token attempt reached the cap. Each number describes its own cohort.

## Scalar recurrence and irregular time

- The published CfC cell matched the analytic pure-leak solution on each of eight elapsed times. Maximum absolute error was 0 for CfC, 0.05075069 for the fixed elapsed-time control, 0.01599121 for LTC with six unfolds, and 0.001053636 for LTC with 96 unfolds. Refining the solver improved or preserved accuracy at all eight times. The native job took 1.065 seconds. The coefficients were set from the scalar equation. [Published cells](https://github.com/raminmh/CfC/tree/3ebaa0307a280c5a9ee8261fdf733ad9bd5636ad)
- The published float64 vanilla sLSTM pointwise cell matched the independently computed unstabilized scalar recurrence on eight deterministic gate sequences, with maximum error 1.1102e-16 and exact zero on all reset controls. The native job took 1.065 seconds. The inputs exercise the recurrence directly without a trained language checkpoint. [Signed xLSTM v2.0.6 source](https://github.com/NX-AI/xlstm/tree/a5f07ea9f36936bd4c9099fb53260dfe004a3d37)

## Released Diffusion-LM E2E checkpoint

On eight E2E public test references from distinct restaurants, exact lexical reconstruction was 5/8 when applying the released token head to the noisy input, 1/8 after a single native clean-state estimate, and 2/8 after 17 deterministic DDIM evaluations. The same arms matched 103/111, 101/111 and 103/111 individual tokens. The longer sampler ties direct decoding at token level and recovers fewer complete references at the registered noise step 256. The native three-arm run took 10.522 seconds. The release-folder checkpoint is the author's 16-dimensional EMA at training step 200,000. The conditional guidance row remains unavailable because the original separately trained classifier weights were absent from the release, and the author directs users to train them. [Generator release](https://github.com/XiangLi1999/Diffusion-LM/issues/41#issuecomment-1320825840) · [Pinned E2E split and code](https://github.com/XiangLi1999/Diffusion-LM/tree/759889d58ef38e2eed41a8c34db8032e072826f4) · [Classifier author guidance](https://github.com/XiangLi1999/Diffusion-LM/issues/46#issuecomment-1320822484)

## Original CTM, mLSTM and Mamba-2 attempts

| Attempt | Terminal observation | Scoped follow-up |
|---|---|---|
| CTM Maze Large | Strict safetensors loading rejected the two serialized right-hand aliases after 1.602 s. | Replay the same full state with strict PyTorch loading and verify all four index tensors against the upstream first-last ranges. |
| xLSTM matrix-memory 164.11M | Transformers 4.57.6 raised a Tensor-as-function error in its native chunkwise path after 5.318 s. | Replay the same eight inputs with published Transformers 5.15.0 native CPU kernels. |
| Mamba-2 130M | Its CPU fallback exceeded the 180-second cap with eight 96-token units. | Use a separately registered two-article 16+8-token workload, keeping the CPU cap and parity rubric. |

[CTM checkpoint](https://huggingface.co/SakanaAI/ctm-maze-large/tree/dbe870b6f78b04288c65084c9c2ed5d221a362ae) · [NX-AI CPU kernel configuration](https://github.com/NX-AI/xlstm#recommendation-for-other-hardware) · [Transformers 5.15.0 mLSTM source](https://github.com/huggingface/transformers/blob/v5.15.0/src/transformers/models/xlstm/modeling_xlstm.py) · [Mamba-2 checkpoint](https://huggingface.co/state-spaces/mamba2-130m/tree/3a5aea0c25d0fb43cc360e2c2aac82c26e3eed49)

## CTM compatibility result

The strict PyTorch checkpoint load checked the two action buffers against indices 2016–2047 and the two output buffers against indices 0–63. The recovered model used the same eight public 39×39 mazes and their same frozen projections. Its most-certain readout from 75 ticks matched 7/8 published 100-action prefixes, compared with 0/8 at the first tick and 8/8 for breadth-first search. Exactly two mazes have a full shortest route within the output budget. The model reached both in the minimum number of steps, compared with neither at the first tick. Its selected ticks ranged from 24 to 75. The native run took 20.138 seconds. [Pinned upstream implementation](https://github.com/SakanaAI/continuous-thought-machines/tree/4a6c9c3a7fb5dc4bca6381cc7883a3b9252c6466)

## Frozen source and raw artifact lineage

| Source revision | Experiment |
|---|---|
| `07806a4b1aeabe9fbfd530e2a0597bc9562992b0` | Original six recurrence cohorts |
| `86f5804a178415042c940e41c3d4aca2f4921c7c` | Diffusion-LM E2E |
| `7806979607d78dfc63b82c60f32ca4f1b8a8ac91` | sLSTM scalar |
| `9645d2fda1432bcc25068d548edacfa4141591dd` | G1l final registered adapter |
| `d716e1ac28edad8dffc9b7dc6b5443ce611de731` | CTM and mLSTM compatibility follow-up, short Mamba-2 |

Raw files live below `/data/violet/x29-runs/dynamics`. Core recurrence trials use `workers`, `outputs` and `logs`. Diffusion-LM uses `diffusion` and the sLSTM/G1l pair uses `extra`. The default Fabric receipts are under `fabric`. The signed isolated campaign verified 25 distinct canonical rows. Normalized records and their exact readbacks are retained under `isolated`. The default path rejected new leases once the active generation cap was reached. The attempt index preserves both states. `e2e-score-1`, `rwkv7-score-1`, `slstm-native-1` and `g1-native-2` have terminal launch-failed receipts before worker startup because the shared service name was still loaded. The later attempts use the same source, data, rubric and resource caps. The first G1 queue request was withdrawn before admission after inspection of the official recurrent state interface. Its command and zero-byte outputs remain in the archive.

[Attempt and Fabric index](attempts.tsv) · [Raw artifact SHA-256 manifest](result-artifacts.sha256)
