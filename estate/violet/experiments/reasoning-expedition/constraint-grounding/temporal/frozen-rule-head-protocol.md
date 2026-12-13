# Test a frozen checkpoint as a typed rule proposer

## Hypothesis

A small trained readout of pretrained contextual features may recover
the published room rule on more fresh instructions than native
retrieval or equally supervised readouts of lexical and reset
contextual features. The exact CleanUp compiler previously found
the published rule in the available deck on all 24 held cases, while
the history-judgment route matched five. This study asks about
proposal quality with that output representation.
[Prior evidence](cleanup-compiled-result.md)

## Split and controls

Reserve a fresh 24–32 instruction panel from the public CleanUp World
navigation corpus. Group normalized strings and conservatively
normalized room-name-masked templates. Exclude groups that touch any
of the three earlier 24-case panels. Keep groups disjoint between
training and held folds. Include four groups with a source-documented
opposite-order pair. Collect whole groups by a deterministic hash.
Retain malformed, ambiguous, and out-of-deck answers in the denominator.
The independent evaluator holds the labels and records rule coverage.

Train only the rank-four head. Its input is the final context vector
from cached Qwen2.5-Coder-0.5B-Instruct at the pinned revision.
The paired reset control keeps the tokenizer and pretrained input
embeddings and starts all contextual blocks from the model initializer.
The lexical control uses deterministic signed hashing of unigrams
and bigrams into 896 coordinates. All three arms share 100 full-batch
AdamW updates, learning rate 0.025, training examples, seed 117,
train-only scaling and the same number of learned weights. Fit the
head on development data and predict each held command once.

Use the prior native five-neighbor retrieval rule as a standalone
control with the same training TSV. Also measure the pinned original
donor's one-token constrained choice between letter-coded training
formulas through its unchanged tied language head. This is a
diagnostic control with access to the deck and no supervised fit.
Use the same sorted deck and a fixed choice prompt. Run one isolated
offline CPU worker, preserve the checkpoint as a read-only input, and
seal all predictions before exposing held labels.

## Evaluation and decision

Compare all candidates by unrestricted temporal equivalence to the
published reference over four Boolean room propositions. Report every
arm's correct and wrong counts, the training-deck coverage ceiling,
both-correct order pairs, paired gains and losses, exact one-sided
conditional tests, elapsed time and worker peak memory.

Promote the pretrained representation for a replication only if it
clears four net cases and one-sided exact conditional `p <= 0.10`
against each of native, lexical and reset controls. No weighting or
post-score threshold changes are applied. The original prompt
comparison is diagnostic and does not enter the gate. The readout
proposes a label from a fixed deck and sees source annotations only
during fitting. Evidence pertains to an output mapping on this
workload and leaves general rule induction, physical execution and
mechanistic use of the features by the original decoder open.
