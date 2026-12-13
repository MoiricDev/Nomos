# Taxi rule selection with and without a distinguishing example

An executable simulator can disprove a proposed completion rule.
The remaining question is whether adding its counterexample improves
the model's own decision and whether a model adds value to the checker
when both can use the same evidence. [Executable Taxi replay](taxi-result.md)

Select 24 distinct Taxi-v3 reset observations by sorting all 300
by SHA-256 of `violet-taxi-review-v1`, a zero byte, and the decimal
start observation. In the sorted order, assign five cases to each
of four mistaken rules: arrival, attempted drop-off, unloading at
any landmark, and drop-off at the destination without a passenger.
For the last four cases, use the two previously equivalent rules.
Pair each alternative with the exact rule and alternate A/B position.
The correct response is A or B when exactly one is correct, and C on
the equivalent controls. These are constructed alternatives with a
source-authorized option in every menu. The 24 different starts vary
the context while sharing a small set of rule descriptions.

Each model prompt gives the same public task description, two
completion rules, and two simulator records. A record includes its
submitted commands, the final transition's before and after states,
and its actual completion flag. Each case keeps its shortest successful
episode as the first record. In the examples condition, the second
record is one north command from the original start. In the witness
condition, replace the second record with the shortest checked
distinguishing episode for that alternative. The equivalent controls
retain both records. Neither prompt supplies the answer or which rule
the search refuted. The independently rebuilt roster and both endpoint
records must match before scoring.

Score one single-token decision per condition from the same offline
Qwen2.5-1.5B-Instruct FP32 snapshot. Interleave the two prompts per case
in one model load. Both conditions have the same record count, one
output token and identical wording outside the replaced record. Report
realized input-token counts because reachable paths have different
lengths. Score by rule and record whether any of the four controls
change across conditions. A gain of at least two correct choices on
the twenty altered rules with no additional wrong control decisions
qualifies as a development signal for targeted evidence.

Compare the model alone, the endpoint checker alone, and their
composition at the same condition and with the same permitted
certificate. The endpoint checker evaluates each candidate predicate
on the two observed transitions. Admit a unique compatible rule, or
hold when both remain. The certificate-enabled checker may also
admit both if their equivalence was established by the prior bounded
Taxi check. The composition requires the model and the same checker
to agree before admission. Report right choices, wrong admissions
and holds separately. A model veto can reduce admissions. A claimed
architectural benefit requires independently measured advantage over
both standalone systems under an equivalent evidence and cost budget.

The experiment uses one checkpoint and prewritten rule alternatives
in one deterministic environment. It measures decision behavior on
this menu. It leaves open how a model would propose its own rules
and whether a verifier can compile those rules across new domains.
