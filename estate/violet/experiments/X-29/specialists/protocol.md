# Specialist replay protocol

Replay public task cohorts frozen in X-25 and X-27 with their original stage
boundaries. Single-worker CPU runs use the X-29 shared lock and the Violet
worker with zero worker swap. The release identities, candidate input bytes,
output receipts and separate grader inputs determine each claim. Cohorts are
reused and can have unknown training exposure. Scores estimate replay behavior
conditional on a release and task, with no cross-architecture ranking.

- XSum and TinyStories run the X-27 released NCM generator and tokenizer. For
  XSum, rescore exact source-visible lead and model summaries against official
  references. Retain the prior separate groundedness audit as historical
  evidence. For TinyStories, check code and text restoration and token drift.
- Score LeWM's factual second-horizon target encoder error against persistence.
  Report separately how often native candidate reranking identifies the
  recorded action plan. The logged data supply no new manipulation test.
- Replay CRAM graph pairs and EBR graph rollouts with the original task
  adapters. Check supplied legal versus foil energy order separately from
  generated coloring validity and reference equality.
- Replay both GPT-2 and Mamba on XSum shard 1 with unchanged bytes and the
  original same-shape norm-matched control and restoration. Report paired
  matched-byte prefix likelihood and same-arm intact versus rotated context.
- Replay Coconut and CODI answer outputs with the separate exact answer keys.
  The full published CODI cohort can be read from frozen outputs. A rerun of
  the first batch tests fresh execution of the original setup.
- Score exact recovery of Text8 edits using held-aside originals and compare
  native, train-only bigram, swapped rate head and restored head. Rescore
  Open-dCoder operator choices with upstream native Rust tests.
- Replay the X-25 Qwen final-layer BF16 column edit, matched sham and original
  checkpoint on the previously sealed public Exercism projection. Revert the
  physical target edit by replacing the affected column from the original
  checkpoint and require the complete restored file digest and restored
  candidate outputs to match baseline. Re-execute the upstream tests under the
  frozen native harness. Report per-arm counts and paired switches, including
  the cases the edit harms.

Current outputs and any historical inputs used for score-only replay are
labelled separately. Report worker failures as execution outcomes.

The eight-case CODI rerun had no completed output when the worker was stopped.
Its historical source receipt records a 317-second run, beyond the 170-second
worker command budget. Keep the interrupted attempt. Use the first public
query for fresh batched-versus-serial parity and the original full 48-case
archive for the exact answer comparison. The single replay has no inferential
weight.
