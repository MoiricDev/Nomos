# Additional transition families

The [capacity-matched benchmark release](../README.md#benchmark-release) uses these same mechanisms. The results below describe the earlier structural audit.

This audit adds reversible bounded motion, staged arithmetic with overflow, and ordered ring movement. Each family exposes one coordinate, with divergent futures possible at the same initial public value. The latch pilot remains a separate dataset.

GPT-6 Luna derived a reference transition function and six worked traces from the frozen world definitions before candidate implementation. Codex CLI 0.167.1 ran in an ephemeral read-only session with reasoning effort none. Session `01a1eda0-220d-7873-872c-86b54900f29c` used the [prompt](fixtures/luna-prompt.md) followed by the [world specification](fixtures/worlds.json) and took 20.79 seconds in the [CPU worker](fixtures/luna-worker.json). The parsed [response](fixtures/luna-response.json) preserves the independent expected values.

The candidate at `458c04e` matched all 792 finite one-step transitions, all six worked traces, and all 13,376 steps in 4,672 generated traces. The partition audit kept 18 semantic families and all 844 canonical candidate groups disjoint. Repeated exports were byte-identical. The shifted rules changed 12 reservoir, three escrow and 24 rotor transitions compared with the regular rules at the same boundary. [Audit counts and export hashes](runs/families-v1/audit.json) · [Worker receipt](runs/families-v1/worker.json) · [Frozen inputs](runs/families-v1/inputs.sha256)

The [protocol](fixtures/protocol.md) defines what each holdout exhibits. Because public finite capacities distinguish semantic families and correlate with their partitions, these results establish structural coverage and deterministic replay. Distribution-matched IID transfer, independent OOD effects, and generalization to unseen mechanism classes remain unmeasured.

From the repository root, replay with the original worker policy and an empty output directory.

```sh
published=$PWD/experiments/X-02/families/runs/families-v1
out=$(mktemp -d)
git worktree add --detach "$out/tree" 458c04e
(
    cd "$out/tree"
    sha256sum -c "$published/inputs.sha256"
    ./workflow/run-cpu --receipt "$out/worker.json" -- \
        experiments/X-02/families/run-audit "$out/families"
)
cmp "$out/families/first/audit.json" "$published/audit.json"
git worktree remove "$out/tree"
```
