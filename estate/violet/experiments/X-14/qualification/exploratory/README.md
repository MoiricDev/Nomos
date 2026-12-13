# Exploratory frozen-model guidance

We ran one development and two held-out turns per arm with GPT-6 Luna through ephemeral read-only Codex CLI 0.167.1 sessions. Both adaptive arms carried a model-written lesson from the development turn into fresh held-out sessions. Both fixed arms spent the same development turn and kept the base guidance. Typed lookup used preassigned public scope and both model arms saw raw question text and retrieved records. The catalogue and all receipts were synthetic. [Preregistration](preregistration.md)

| Condition | Supported held-out answers | Total input | Cached input | Output | Wall time |
| --- | ---: | ---: | ---: | ---: | ---: |
| Fixed + BM25 | 2/2 | 55,234 | 0 | 102 | 11.04 s |
| Adaptive + BM25 | 2/2 | 55,282 | 0 | 103 | 10.69 s |
| Fixed + typed | 2/2 | 55,715 | 15,744 | 87 | 8.83 s |
| Adaptive + typed | 2/2 | 54,143 | 15,744 | 103 | 9.54 s |

The token and time totals include development. Every arm produced the exact evidence for both the passed receipt and the missing-receipt abstention. All 12 turns reported usage below the preregistered per-turn ceilings, with zero tool events. The fixed/typed model nevertheless gave an incorrect development response despite receiving the correct feedback in its prompt. Development answers did not count toward held-out accuracy. [Scores and paired contrasts](runs/guidance-v1/score.json) · [Prompts, CLI events, and worker receipts](runs/guidance-v1/turns)

Adaptive versus fixed BM25 had zero supported-answer gain and a 0.089% gross token difference with no reported cache hits. Adaptive versus fixed typed differed by 2.87% and adaptive typed versus adaptive BM25 by 2.10%. Both exceeded the 2% matched-envelope criterion. Fixed typed versus fixed BM25 was within the gross envelope at 0.84%, with different cached input. Exact token equality, equal billed costs, and equivalent model compute remain unverified. The two held-out cases reached the accuracy ceiling with the base prompt, so the experiment had no room to detect an improvement on those cases. The [confirmatory study](../fixtures/harness-preregistration.md) remains open.

Before inference, the [sealed derivation](fixtures/sealed/derive.py) computed the key from the new public corpus, using the catalogue logic from Terra's earlier independent checker. No earlier key was used. The model saw the development feedback, and each held-out response used only the raw question, retrieved records, fixed instructions, and an adaptive lesson when applicable.

The local CLI help and generated app-server TurnStartParams schema expose no completion-token cap. The measured ceilings were applied after execution using reported CLI turn usage. The traces report aggregate CLI usage, which includes agent harness overhead. No tool event was observed in any turn. The worker receipts pin the source revision, command and CPU resource readback.

Offline replay from the repository root requires no further model calls.

```sh
study=experiments/X-14/qualification/exploratory
published=$PWD/$study/runs/guidance-v1
out=$(mktemp -d)
git worktree add --detach "$out/tree" 9dc8436
(
    cd "$out/tree"
    sha256sum -c "$published/inputs.sha256"
    (cd "$published" && sha256sum -c turns.sha256)
    ./workflow/run-cpu --receipt "$out/worker.json" -- \
        python3 -B "$study/trial.py" score "$published/turns" \
        "$study/fixtures/sealed/answer-key.jsonl" > "$out/score.json"
)
cmp "$out/score.json" "$published/score.json"
git worktree remove "$out/tree"
```
