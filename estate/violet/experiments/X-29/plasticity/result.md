# Native plasticity checks

## Released TTT-Linear

The same released 125M-class TTT-Linear checkpoint scored 4.395232 bits per token with the configured inner update and 5.945090 with its base rate set to zero in all 12 layers. The paired difference was 1.549858 bits per token and every one of eight article continuations favored the native rate. Each continuation supplied 16 targets. The independently graded readouts established exact native-restored tensor identity on all eight cases and exact prefix-logit identity after the suffix change in both arms. The [prospective protocol](protocol.md) defines the comparison and [input manifest](inputs.json) records the projection and checkpoint hashes.

This result measures the contribution of the trained model's configured updates on short continuations. The eight articles were selected by a fixed development projection and their exclusion from checkpoint training is unverified. Dynamic memory capacity, retention across episodes, and adaptation to corrections remain open. The release revision is `8925d60c24c836b38952e9ef5ecdc445156a7884` and native execution used CPU PyTorch 2.8.0 with a 2-physical-core allocation. Inference took 8.437722 seconds at the command boundary, with 1,068,261,376 bytes peak cgroup memory. Independent Rust scoring took 3.033950 seconds including build.

## Released TTT-MLP

The sibling scored 4.536818 bits per token at its configured inner rate of 0.1 and 6.152238 at zero. The 1.615420-bit difference favored the configured rate on all eight article continuations. Restored full predictive tensors matched exactly on all eight, and the first article's suffix check preserved prefix logits exactly in both arms. Native inference and separate Rust readout scoring took 10.006177 seconds at the command boundary, peaking at 978,038,784 cgroup bytes on two physical cores. The public checkpoint revision is `41ae5c79b155272d054b8b28ed3a558ebc25797d`. Its corpus inclusion and inter-episode persistence are open. Architecture gaps between independently trained checkpoints remain open. [MLP protocol](mlp-protocol.md) · [MLP input and weight manifest](mlp-inputs.json)

## From-scratch local-learning probes

The eight untouched MNIST images gave 2/8 correct for centered equilibrium propagation and backpropagation through the same 20-step native free-forward model. The initial model gave 1/8. Mean half-squared error was 0.432937 for centered equilibrium propagation, 0.431517 for backpropagation, and 0.481806 before fitting. Both fits started from the same initialization and saw four passes through the same 1,024 images, with the prospectively chosen rule-specific rates. This yields a small loss reduction under each learning rule. Accuracy on eight images leaves relative generalization unresolved.

The author BDH-GPU architecture reduced held-out Tiny Shakespeare loss from 8.007046 to 5.054637 bits per byte after its 15,360 training targets. Its same-exposure smoothed bigram comparator scored 3.874984 bits per byte on the identical 512 test targets. Independent grading re-counted the training bigram transitions and checked the suffix projection. This comparison uses the native author model with a 40,960-parameter CPU downsizing. The comparator win limits evidence for this fit and budget. [Prospective protocols and source revisions](local-learning/protocol.md)

On a two-physical-core allocation, one Violet worker ran both toy families and the independent readout checker in 8.370917 command seconds, with 292,491,264 bytes peak cgroup memory. Candidate and scorer files in the worker source revision were byte-equal to their separately frozen versions.

## Released e-prop numerical examples

The alias-corrected author factorization graph had a maximum squared error of 1.168251e-14 relative to the reference maximum absolute value, with rotated rows yielding 1.0. The comparator is BPTT and the factorization uses its exact learning signal. The separate symmetric graph produced all-zero gradients on both sides at seed 1337, leaving that run's symmetric comparison uninformative. All six fixed follow-up seeds had a nonzero symmetric reference. Their explicit eligibility-trace gradients matched stop-gradient autodiff with normalized maximum squared error at most 1.431037e-14, while the rotated-row errors were at least 1.0. The two-core TensorFlow 1.15.5 worker took 13.413578 seconds and peaked at 631,726,080 cgroup bytes. Training-task performance remains open. [Frozen numerical protocol and follow-up seeds](eprop/protocol.md)

## Graphiti with embedded FalkorDBLite

All eight cases passed with zero skips, errors or failures. Four author cases covered temporal resolution with deterministic model substitutions. Three unchanged author cases exercised real embedded writes, reads, merges and handling of deleted edges. One local check used the same embedded fixture to record a known conflict and verified both edge timestamps through database reads. The same public BM25 query returned both facts unfiltered, the old fact at its historical start, and the current fact at its inclusive start. The change-set repair reported zero model calls. This supports deterministic temporal handling of supplied conflicts within the embedded backend. Automatic extraction and contradiction recognition, reconnect durability, generated answer quality and real workload costs remain open. [Prospective protocol and case list](graphiti/protocol.md)

The 0.31.2 source used pinned CPython 3.12 dependencies, including FalkorDBLite 0.10.0. The 39-package overlay occupied 185 MiB. The two-core process took 64.217439 command seconds with 281,862,144 bytes peak cgroup memory. The worker logged Pydantic deprecation and an unawaited Redis shutdown coroutine, and the isolated worker exited successfully. The warnings limit conclusions about clean embedded shutdown.

## Retained attempts

The first TTT-MLP worker stopped before producing predictions because the bridge expected TTT-Linear's 1.0 rate. The separately released MLP config specifies 0.1. The retry compares that configured MLP rate with zero. [Sibling protocol](mlp-protocol.md)

The first e-prop worker reached the legacy TensorFlow graph and stopped at an undefined output reference in the pinned symmetric example. The corrected bridge maps the output label to the automatic gradient tensor the author computes in that same example. [Numerical-check protocol and prior failure](eprop/protocol.md)

## Archived evidence

Archive root is `/data/violet/x29-runs/plasticity`.

| Probe | Prospective protocol commit | Candidate commit | Score reader commit |
| --- | --- | --- | --- |
| TTT-Linear | `fcfa7940986e7e94303d2a51e190151af8ae4e11` | `913e8e44ae2fc5037079f585353511051d4b417d` | `87019e13d20a6f961d4fcdb278e25d759a02504b` |
| TTT-MLP | `2d5cc16127e0bb372bd8c104450349d71854d695` | `86a1462573101f1ca88e4b57c26ad5455652162d` | `86a1462573101f1ca88e4b57c26ad5455652162d` |
| Graphiti temporal checks | `3ac37362c2f033a8c6d59d46d3ac6a2cbf4a00c4` | `15312ecd3641c3a7436902546905d1146dbd9431` | `8abbfca805a15f486a6d30675a727721aa31dfc8` |
| E-prop follow-up | `2568eaef99b0d51d583378615e764dce7f9a268a` | `77d7aa9439a9e2f0f2b7b2cecd13cc1a124c2879` | `77d7aa9439a9e2f0f2b7b2cecd13cc1a124c2879` |
| Centered equilibrium propagation and BDH-GPU | `f376c5007746f6378240c087205c9f0177b1d42f` | `e245635c4c463a42f5bc834e64a780a859669fd1` | `7306647cb21e236cfefa9c132414efb905310241` |

| Artifact | SHA-256 |
| --- | --- |
| TTT `predictions.jsonl` | `568c85197e22e4ffb25515cbcac974070840ed22637b76213620b0f9230a619c` |
| TTT `ttt-summary.json` | `5f5389e73403b90937c43be65727909a7014f81b7b7fbb55f0472ab19ff2339f` |
| TTT `ttt-native.worker.json` | `099d3f76c342f07cbf0b08b4a4d7ba8efd91a3d4ee0d680ccdddc5b5b48e7165` |
| TTT `ttt-score.worker.json` | `ec1736fa17c83bd4920ecd0ba7e8bc1fa4e78c5548ef9914f160a6b4e926c02b` |
| Toy `toy-summary.json` | `9eb5353f156889d5e43b385bbd1b562be32e0fe3405018f26b3bf3ea6cc5b523` |
| Toy `toy-fit.worker.json` | `f36393a89e651e8770f3b64f76f403a976a40f7baa01c22602828fb1cdd458e2` |
| EqProp `toy-eqprop/predictions.json` | `1077ca11cd379bb6aa0105e91db54044b96ae50d2ff3804ca7d68e737fff1ecf` |
| BDH `toy-bdh/predictions.json` | `1490d100218cd99c42f61ce2272f199b0636154088d41a23cb235099769ef54e` |
| MLP attempt 1 `ttt-mlp/worker.json` | `1180ff260a76d723bdc7f73124ba02f4fd3e516ce20276230428ac532e1aa066` |
| E-prop attempt 1 `eprop-native.worker.json` | `be37789861a99762c651c3d28bcf01bc7816231db9803dd0226a2470860abaa5` |
| E-prop attempt 1 `eprop.stderr` | `4a9dbcb928f542c23c4332038fe16275d2ce39b295a7851867152b4187321b1d` |
| E-prop attempt 2 `eprop-corrected.worker.json` | `533e2805dd6d911cb77f6aeea99eb2706d8140194d286ed1d57d7e9c89d04c96` |
| E-prop attempt 2 `eprop-corrected-raw.json` | `aa37f3c447b9a7484d7f6c8a24ddb89588b1837e71fd5512ea84aaa3fbe86939` |
| MLP `ttt-mlp/summary.json` | `a23bf1d44d92d50c50c44c63a805c2e01791775acfb8c1034d3bc5d5996524b2` |
| MLP `ttt-mlp/predictions.jsonl` | `1574a3cc755acdb393b771288a16178d909c6cffc83a7a9484f32c054a859e67` |
| MLP `ttt-mlp/identity.json` | `2cee2e2808a8316849cf0633a5f45e6c514d714e5524d4cf09108e07ac7e91c6` |
| MLP `ttt-mlp/worker-r2.json` | `235ebd4371a7c840233bbcc65ca44549ad90e76119f5810c7f35d525a53c513d` |
| E-prop follow-up `eprop-followup.worker.json` | `df9035e05a0874986fc1cfe7fc57fa8a5519d90bc9934a28d5824c51144ef445` |
| E-prop follow-up `eprop-followup-raw.json` | `ad4afe1cc9310761b5abf62aeba7dba1fa0014ca482a90828a2c0ff37551bbfe` |
| E-prop follow-up `eprop-followup-summary.json` | `1464616c32f1fbfe8a66833735ada2393fa1dd3b93ebc521fadf3b5427f24f02` |
| Graphiti `graphiti/native.worker.json` | `076aecea9af4b49be64980df78e9c8117a4df60b2d2011eddc3ebffa940e18cf` |
| Graphiti `graphiti/test-output/summary.json` | `44aa540557027710bd69e7cb57333fa148d44ce7e4747c96f6e38c428a627708` |
| Graphiti `graphiti/test-output/junit.xml` | `8baa7f687f0ac808fa9b95a556af9a7adc8eab96fe27764647b5f347908c8a67` |
| Graphiti `graphiti/test-output/stdout.log` | `3ef5bdd0ac854eb9898deb7cfe6a553e64cd57243e3f82e29d246e132afee965` |
| Graphiti `graphiti/test-output/stderr.log` | `5c03a8ac567263b40d12d87bbbfd0ef1513af7604a1bb07af94d7a4cb4113e35` |
