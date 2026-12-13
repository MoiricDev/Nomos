# Matched observation windows and separate answer and citation channels

Use the four eligible questions from the existing NExT-GQA validation
clip. The official 47-second clock, source digest and annotation keys
remain frozen. No test videos or labels enter this development run.
The three arms are question only, question with coarse reports, and
question with two-scale reports. Both report arms get the same five
speech segments. The visual treatment changes how the four-panel
contact sheets sample the timeline.

The coarse schedule has two 30-second windows clipped to the source
clock. The treatment is the union of 4- and 16-second windows with
strides equal to width. Reuse one full clip decode and the existing
half-open frame contract to render both schedules. Use the same model,
vision prompt, backend, generation budget and contact dimensions for
all 17 contacts. Report end-to-end projection and observation wall
time, grouped work and measured GPU memory where available. The
observation timing is shared across the two arms in one invocation.
Per-arm latency requires separate timed runs.

The text model receives the question and original options and returns
a candidate answer. A second call receives the same report packet
and selected answer and may return one existing report alias. Answer
and citation decoding are independent so a malformed citation cannot
invalidate a correctly decoded choice. Input and output ceilings are
1,500 and 16 tokens for each call. Record absent, out-of-budget,
malformed and abstaining results over all enrolled questions. Model
context measurements and request limits remain part of the receipt.

Freeze report and prediction artifacts before opening the score key.
For each evidence arm, report its ceiling with perfect interval
selection and its actual admitted, localized, and correct-and-localized
answers using both native IoP and the IoU control at 0.5. Qualify
transport with four answer decisions in each arm and a separately
attributable citation outcome for every answered evidence case. A
question has semantic support only when the submitted report gives a
concrete observation that distinguishes the selected correct option
from the other plausible options and the source supports that
observation within the report's own interval. Count ambiguous or
unverifiable support separately. Keep native timing grades unchanged.

This previously used clip is an adapter check. Positive scope is
complete operation, timing expressiveness, and discovered failure
modes. Fresh-source claims need a disjoint, independently enrolled
comparison with matched evidence and measured observation costs.
