# Normalization comparison on the public reservoir

Compare one globally normalized trajectory energy model with an
autoregressive model of the same size on the frozen fitted-control
census. Both use only visible traces, the same anonymous probe
panel, and the same query options. The paired recurrence, optimizer,
training-only selection procedure, and resource limits are specified
in the [implementation contract](neural-interface.md).

The energy arm normalizes over every visible continuation of each
training tail, including sequences that miss the later query goal.
The autoregressive arm normalizes each next level before advancing.
An observed continuation is positive evidence. Other continuations
receive finite scores. Only the independent transition replay can
establish that a proposed path has zero support.

The public development gate is three absolute points over the strongest
of the fixed edge, history, HMM, and matched autoregressive controls
on both the ordinary matched-impossible panel and the full combined-rule
census. Compute scores on all realized trials, including unreachable
goals. The exact public library and the privileged known-rule oracle
remain information references rather than learned competitors.
This is one fixed-seed development comparison. A passing gate would
justify a separate independently authored and sealed unseen rule,
fresh ordinary queries, and confirmation across fixed seeds.

Bind the fitted inputs and baseline result without storing duplicate
traces or forecasts for identical payloads. Freeze both paired
neural forecasts before scoring. Charge fitting, adaptation, forecast
delivery, and grading separately when the implementation reports them.
Use one physical CPU core and at most two worker-hours total.
