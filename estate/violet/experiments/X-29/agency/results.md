# X-29 · Public Layer 6 development results

The [initial protocol](protocol.md) and [additional protocol](extension-protocol.md) freeze the inputs, matching rules and interpretation boundaries. Local receipts and detailed traces are under `/data/violet/x29-runs/agency`.

## Counterexample-guided abstraction refinement

The Rust explicit-state implementation and the concrete fixed-point control agreed with all three declared outcomes. A separate Python readback independently computed graph closure and tested the concrete violation certificate against the public input.

| Case | Coarse states | Refinements | Final quotient states | Property |
|---|---:|---:|---:|---|
| Published traffic light | 2 | 1 | 3 | true |
| Reachable yellow self-loop | 2 | 0 | 2 | false |
| Unreachable merged self-loop | 2 | 2 | 4 | true |

The published abstraction produced the spurious path from red into the combined green/yellow block and then around its self-loop. Splitting that block resolved the path. The reachable mutation retained a real violation with concrete prefix `red → green → yellow` and cycle `yellow → yellow`. The unreachable mutation produced two spurious coarse lassos before refinement established the property. The direct control and these graphs have only three or four concrete states. This check establishes the published behavior and two scoped controls.

- Worker `traffic-02` exited 0. Candidate logic was frozen at `f8fa7f46e7df453326d6e0d43cd72b86d7a121ba`; the worker checkout was `b71259e872da3d05314e928b247af0b9bb043e43`. It compiled with Rust 1.100.0 edition 2024 then executed in a network-disabled sandbox under two physical cores. The full invocation took 0.365 s including compilation and sandbox setup.
- Receipt SHA-256 `093b88ef33757b0e5bcabe6976c09f73c0b01416f763decf9ba1fd04107fba1d`. Frozen output SHA-256 `6a47485965cd4857988c04199da10905ee74a2b144079398e18252dcf2c9d31f`. Checked summary SHA-256 `6bd9c6d45903ced5fda569f68e8bb6b32fdb04b3f599750f60edfe1f851c110e`. Fixture SHA-256 `9420f0730974e9e3e31060eb152a170caa9f642a8be8fc0a8b4c119b23ab7e57`. Fabric custody and query visibility were observed.
- Attempt `traffic-01` timed out in the dispatcher queue with no worker start.

## Native pymdp T-maze

All four frozen cases completed the ten-action panel and passed independent readback of legal transitions, planted-state-consistent observations, returns, and the separate reward-only control's values and posterior. The native results use the same pymdp agent twice with a single change to its state information-gain term. A third arm uses the same simulator priors, dynamics and utility through an adaptive Bayesian finite-horizon planner.

| Case | Native gain on, first cue / arm | Native gain off, first cue / arm | Bayesian control, first cue / arm | Ten-action utility, on / off / control |
|---|---|---|---|---:|
| Deterministic left | 1 / left at 4 | none / none | none / none | 14 / 0 / 0 |
| Deterministic right | 1 / right at 4 | none / none | none / none | 14 / 0 / 0 |
| Noisy left | 1 / left at 4 | none / none | none / left at 2 | 18 / 0 / 5 |
| Noisy right | 1 / right at 4 | none / none | none / left at 2 | 18 / 0 / 15 |

The gain-on arm's belief on the planted side immediately after the cue was approximately 1.0 in both deterministic cases and 0.95 in both noisy cases. The gain-off arm stayed in the center throughout. The Bayesian start values matched the frozen arithmetic oracle within 1e-6. All five values in the two-step deterministic setting were zero, so the lowest-index tie rule selected action 0. The three-step noisy setting valued action 4 at 0.585 and the alternatives at zero, so the control reached an arm without seeing the cue. The native objective intervention caused a change in cue visits and observed arm selection in these four pairs. The result uses one common seeded episode per placement with known dynamics, and the two planning implementations have different within-horizon search structures. The observed utility values describe these specific trajectories.

- Worker `tmaze-03` exited 0 on two physical CPU cores in a network-disabled sandbox. The worker checkout was `b6ff5edb3f24399a9bf3b01c40e2f9586482540a` and the final adapter source was frozen at `a3d4a90d2d8893164fd6f880e8e030605e4ecb66`. Backend readback reported CPU, JAX 0.12.1 and NumPy 2.5.5. The whole 12-trajectory invocation took 26.831 seconds including JAX compilation.
- Receipt SHA-256 `cf465012337f0dbc85c9cacc4f4da40dc97ad34f6260d1152cd04f13a224ca71`. Output SHA-256 `ceae95cf37c2f88280d7effb07d50ff6193f0c14b40b10fad334a629f1531f9c`. Checked summary SHA-256 `cd2393d52c33dbb085f2c0d80aeb125ade80e016d05c9465522f72b798fee913`. Fixture SHA-256 `bf6ec2ea72e8be11874940a7f9fd7c7ad81c6bd575b98b5ac6bacbc6cf292afc`. Fabric custody and query visibility were observed.

### Attempt history

Queue attempt `tmaze-01` reached its wait limit before the worker started. Attempt `tmaze-02` exercised the native JAX rollout and reached result serialization on the first case; it failed on the adapter's indexing of discrete observations represented as floating-point values. The partial output contains environment metadata only. The bounded error receipt SHA-256 is `5154f7e997274ad12b6fbfd263b6d6aaec50b3c1d2863f772f13d8811974b328`, with Fabric custody and query visibility observed. Revision `a3d4a90d2d8893164fd6f880e8e030605e4ecb66` checks exact integrality before converting the observation indices.

## Native CausalWorld intervention

The default checked `do_intervention` rejected `goal_block.cartesian_position` in both seed pairs, including the same-position shams. All four calls returned finite observations and preserved the scene. This is a measured interface mismatch between the tutorial-derived Cartesian field and the bounded API tested here. The tutorial demonstrates the related `set_starting_state` entry point. [Pinned tutorial](https://github.com/rr-learning/CausalWorld/blob/1045277101a92c506db42704da28f6e7227d401b/tutorials/interventions/tutorial_five.py)

Both preregistered cylindrical treatment/sham pairs passed. Treatment lowered the visual goal from 0.15 to 0.10 m, and the sham preserved it at 0.15 m. The rigid tool position stayed at `[0, 0, 0.0325]` m immediately after every call. The independent readback recomputed displacements from recorded coordinates. This tests the native simulator's intervention interface in the picking task.

- Worker `causalworld-02` exited 0 in a network-disabled sandbox on two physical cores. The full invocation took 1.365 seconds and recorded Python 3.9.25, Gym 0.17.2, NumPy 1.23.5, and Bullet API 202010061. The exact PyBullet package pin is 3.2.5. The archived environment lock SHA-256 is `450f1e4391e858240cf91a94a551c6cee86731e542a21c3c0753549642ecf0c7`. Source archive SHA-256 `60add08a6fae06bcb51778436d4840b7658c7daa198dfdc7b0f17bd74859f40c`. Worker checkout `fa5cb43edc3b41d996aab13711bab958268a5b9a`.
- Worker receipt SHA-256 `b6da488412e57d5fe158c9f79697005d394e03d77beb1f67a68b40f757101f7a`. Output SHA-256 `eeaec0f207e1aab3908078275f620a03244924197d2720366ffb46ea190bf651`. Checked readback SHA-256 `66dbb694498d817a968bb0d5565a37567c76c07a350bc056a8e8e2c5b0066b60`. Fabric custody and query visibility were observed.

## Native DreamCoder list-task replay

The released solver found programs for 2 of the first 8 published list tasks within the frozen 20-second enumeration budget. It returned the identity function and a map that adds one to each element. Both passed all ten synthesis inputs and all five public suffix examples. Four higher-addend tasks and two index-append tasks had empty frontiers. The released compressor processed the two nonempty frontiers for one iteration, proposed zero candidates, and returned no additional productions. Both returned programs still matched their suffixes. The independent readback checked these two functions with direct arithmetic on the published examples. The observed library outcome covers the two available frontiers in this small related task family. [Released list input](https://github.com/ellisk42/ec/blob/cb0e63f5c33cd2de360b791038b0f5272750270e/data/list_tasks.json)

- Worker `dreamcoder-02` exited 0 in a network-disabled sandbox on two physical cores. The native solver and compressor processed the frozen JSON protocol with one requested thread each. The full invocation took 20.529 seconds. Worker checkout `fa5cb43edc3b41d996aab13711bab958268a5b9a`. Source archive SHA-256 `d5483788999ab3b37650b5f926f67d8024c0fe2eb5705ad03dc39619c3cb2bf4`. Dataset SHA-256 `7f830e871be620cad0f8ee8453e76810258c8c54dccb5cae400abea8eb495d57`. Shipped solver SHA-256 `c45fc5bf2adf5e4a637a3fd66d16f91857215431121c8b7221cd555e48afecab` and compressor SHA-256 `93abce8ddef12a8bd3e12f391c9a1757bd46ea0e2b61411cc8bb8a9519ea2611`.
- Worker receipt SHA-256 `60ba16bca326e4c6f09979aff315e107cb8262ccf38e50828fae96ddc16e4be1`. Output SHA-256 `630ea99ba6961d798bff9655013e378e8932aeacc6e4fed5c2a3ab37d4129b0d`. Checked readback SHA-256 `a51b8dbc0dc243949fbf9be9d167e05c19acea6bd062665c7a3c9bb27448b6f8`. Fabric custody and query visibility were observed.

The [extensions readback](check_extension.py) reproduces both checked summaries from the frozen output files in `/data/violet/x29-runs/agency/extra/attempts`.

### Startup attempt history

- `causalworld-01` loaded native CausalWorld and PyBullet in the sandbox and stopped while constructing TriFinger observations. The source references `np.bool`, which NumPy 1.26.4 removed. No probe ran. The retry uses NumPy 1.23.5 in a separate locked environment, retaining Python 3.9.25, Gym 0.17.2, PyBullet 3.2.5 and the original simulator source. Receipt SHA-256 `ed55e8c7e520afcffb8ed6452e8c0d8c54953102030909b62fc277874521d4db` is Fabric query-visible.
- `dreamcoder-01` stopped on the package initializer's eager import of `dill` through the wider training frontend before running the solver. The release initializer uses those imports for legacy pickle compatibility. The JSON replay retry imports the required upstream source modules through a namespace, which leaves the released DSL, Python evaluator and both native executables unchanged. Receipt SHA-256 `d545451eef7f43ecf20527c1dc1b6f423db1970f89a9bf24f46040ef2fa7ccc2` is Fabric query-visible.

[ReProver source and trace feasibility](reprover-feasibility.md).
