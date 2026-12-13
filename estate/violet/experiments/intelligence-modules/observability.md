# Observing a checkpoint during inference

A saved tensor tells us what values an inference program can read. A forward trace tells us which computations actually ran on a particular input. Join these observations by checkpoint revision, parameter path, input digest and adapter revision. A task score provides an independent outcome for the same module. This study uses the released weights without editing them.

## Evidence collected

* Inventory each checkpoint by artifact hash. Record named tensors, stored shapes, storage types and logical element counts. Distinguish aliases, buffers, unused heads and serialized copies when the loader supplies that information. Identify whether numeric statistics use the full tensor or a deterministic sample and whether they describe stored or decoded values.
* Record native operation or layer names on a representative public case, in execution order when available. Identify observed tensor shapes, numerical summaries or digests, repeated calls and how weights map to these stages. Attach the trace configuration and the baseline for any claim that a hook preserves outputs. Distinguish observed executions, reference code and unobserved stages.
* For a hosted API, retain observable request and output hashes, usage, selector, and timing. For an analytic solver or rule-based control, record the rule, state transition and outcome. These boundaries prevent a missing weight file from appearing as a zero-parameter observation.
* The complete inventories and diagnostic traces live in the private campaign archive. FabricO11y stores records with checkpoint identity, explanatory measurements and links to the hashed evidence. The module map is a discovery index for these records.
* Estimate weight or activation meaning only through a discriminating intervention with a control on fresh cases. Weight magnitudes, names and hidden-vector norms alone cannot identify a capability or explain the cause of an incorrect prediction.

## Concurrent diagnostic

The first cohort pairs the local GPT-2 and Mamba checkpoints on the same public XSum prefix. Keep both models and all child processes inside one 16,000,000,000-byte CPU worker with zero swap. Limit the combined inference threads to six physical cores and synchronize real forward calls. Report the positive intersection of the measured calculation intervals, worker peak and application-level output check. Single-model benchmark measurements retain their own execution conditions. The concurrent run tests whether this pair fits here and preserves the checked outputs. Each additional pair requires its own evidence.
