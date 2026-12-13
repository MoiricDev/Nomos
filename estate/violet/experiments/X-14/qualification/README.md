# Synthetic qualification receipt challenge

An authoritative synthetic inventory states which finalized receipts exist for each exact project, host, gate and revision. The blind inputs include passes, failures, missing receipts, paraphrases and receipts at nearby scopes. The strict scorer requires the complete inventory plus the matching finalized receipt for a supported pass or failure. A supported abstention requires a complete empty inventory. [Protocol](fixtures/protocol.md)

Both deterministic methods gave 8/8 supported answers on the two development families and 24/24 on the six evaluation families, including all six evidence-backed evaluation abstentions. Typed scope lookup returned 42 evaluation records. BM25 returned 192 under the same eight-record cap. The paired supported-accuracy difference was zero in every family. The synthetic challenge demonstrates recovery of affirmative and negative receipts and evidence-backed absence with a complete catalogue. The two arms consumed zero model calls and used a public structured query. [Scores](runs/qualification-v1/score.json) · [Predictions](runs/qualification-v1/predictions.jsonl) · [CPU receipt](runs/qualification-v1/worker.json)

These cases qualify fixture behavior only. None of their records describes actual Violet hardware or experiment runs. The catalogue design enables decisive absence proofs. Inferences from open or incomplete catalogues and transfer to natural-language questions remain open.

The [matched frozen-model preregistration](fixtures/harness-preregistration.md) defines the factorial study, paired margin, budget and decision rule. The read-only Codex CLI route used for independent fixtures exposes no completion output cap and supplies its own hidden agent harness. A backend offering the required request controls is still needed to run the factorial as specified. The separate 12-turn exploration measures development-guidance adaptation on two synthetic held-out questions, with reported per-arm model usage. Confirmatory adaptation effects and unconstrained natural-language scope parsing remain open. [Exploratory results](exploratory/README.md)

From the repository root, replay with the original worker policy and an empty output directory.

```sh
published=$PWD/experiments/X-14/qualification/runs/qualification-v1
out=$(mktemp -d)
git worktree add --detach "$out/tree" 458c04e
(
    cd "$out/tree"
    sha256sum -c "$published/inputs.sha256"
    ./workflow/run-cpu --receipt "$out/worker.json" -- \
        experiments/X-14/qualification/run-challenge "$out/qualification"
)
cmp "$out/qualification/predictions.jsonl" "$published/predictions.jsonl"
cmp "$out/qualification/score.json" "$published/score.json"
git worktree remove "$out/tree"
```
