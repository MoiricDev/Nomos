# Reading the same conversation with two memory budgets

Five local LongMemEval variants read six complete development histories from the cleaned S release. The histories contained 2,942 chronological turns. At the 32 KiB serialized-state cap, all five variants gave the same answers and cited the same evidence for all six questions after fresh-process restoration. The sentence-to-fact parser admitted zero structured bindings. The answers came from the excerpt fallback shared by all five variants.

Two of the six histories were run again under the 4 KiB cap used by the hosted adapter. All five local variants again agreed within that budget. Changing the budget changed both answers and both sets of cited evidence relative to the corresponding 32 KiB runs, and one answer became an abstention. This comparison establishes that storage capacity changed these outputs. The observation alone does not identify which answers were semantically correct.

These six public-development histories are distinct from the registered source roster. The candidate received the question without its source-side question date under the frozen interface. [Run boundaries, input hashes and FabricO11y receipts](../h3/README.md)
