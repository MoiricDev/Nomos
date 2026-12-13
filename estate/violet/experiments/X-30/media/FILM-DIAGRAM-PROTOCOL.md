# Do diagram readbacks help answer questions about full films?

The [full-film archive](../disposition.md#full-creator-films) contains
complete observation runs for Veritasium, Kurzgesagt, and 3Blue1Brown. The
original four-way comparison used prior knowledge, speech, flat speech and
image reports, and reports with structured provisional claims. This follow-up
adds the registered fifth route. It reuses the original cases as a diagnostic.
An improvement would require confirmation on fresh sources before promotion.

## Matched inputs

Each film has 12 evidence questions, eight transfer cases in four pairs, and
three separate early, late and masked controls. The sealed typed packet
provides the question, exact millisecond cutoff, reports, proposal ordering,
and report mask. The new local comparison reruns that untouched typed prompt
and pairs it with a version that appends a SmolVLM readback of an SVG. Both use
the original CPU Qwen checkpoint, 1,536 input-token ceiling, 96 generated-token
ceiling, greedy decoding, and existing offline model runner. Pair execution
order alternates by case. Record realized prompt token counts and compare fresh
typed results to the original typed responses.

The renderer draws the last two provisional claims in the sealed packet
order, or one if only one is present. It shows the entity, relationship, value,
scope, effective time and cited report aliases. It receives those proposals
alone. The image reader receives only the diagram and a fixed read instruction.
There is no question in the image or image read request. The rendered prompt
retains every field of the original typed prompt and appends at most 320
characters of readback, encoded as a JSON string. The PNG, model response and
text request are frozen with digests. A missing diagram or readback remains
unavailable in the denominator. A model context-limit response also remains in
the denominator. The rendered route pays for its extra raster and vision
stages. Report those costs and Qwen batch times separately.

## Independent check and decision

Keep the private keys out of the candidate process and freeze all candidate
files before opening them. Independently verify both new arms against the
original source, roster, timestamp and citation contract. Score accepted answer
aliases and original report-localization exactly as in X-31. A positive
grounded result still requires separate review of whether the original source
and the cited retained reports support the answer. A diagram or a readback
supplies no new admissible citation. Rebuild the raster from the sealed
proposals, including for masked controls, and check reproducibility. Use only
primary cases in the primary metrics. Record grounded evidence answers,
grounded transfers and pairs, missing and malformed outputs, and paired changes
over fresh typed and the historical flat comparison.

Consider a new held-source confirmation only with at least three additional
grounded transfers over both matched typed and historical flat comparison,
positive gains on at least two of the three films over each, complete paired
accounting, and no cutoff, mask or citation violations that affect credit.
Report control outcomes separately. Removing the appended readback only
measures the contribution of displaying the same underlying evidence.
Withdrawal eligibility asks whether relevant underlying support was removed and
whether no alternative support remains. The original film diagnostic had zero
eligible withdrawals. A new eligible withdrawal experiment needs independently
verified late support and a sufficient set of genuinely unsupported masked
packets.
