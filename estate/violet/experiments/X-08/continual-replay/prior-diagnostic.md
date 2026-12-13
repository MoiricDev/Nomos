# Does the classifier favor the most recent classes?

The main run missed its retention limit. The fixed training mixture gives
each new digit about four times the updates of an individual old digit by
the fifth episode. This supplemental analysis uses those observed training
frequencies to ask whether a classifier adjustment can recover previously
learned digits without changing its features, training or stored examples.
It was added after inspecting the primary scores and uses the same test
images. It supplies a mechanism check, without changing the primary result.
[Logit adjustment](https://arxiv.org/abs/2007.07314)

Use the final uniform and balanced reservoir checkpoints from all five
seeds. Freeze two arms, the unchanged checkpoint and a readout whose
output bias for class `c` is reduced by `ln(n_c / 8192)`. Here `n_c`
counts that class's fifth-episode appearances. Each new digit has 2,048
appearances from the required current batch across both epochs. Add the
actual supplemental counts for every class. Only the ten output biases
may change. This is the single correction corresponding to a uniform
target prior under pure prior shift. It uses no evaluation labels, score
fitting or tuned correction strength. FIFO and current-only training
have zero exposure to some classes in the final episode. This diagnostic
does not apply the logarithmic rule to those zero frequencies.

Run both readouts in the image-only sandbox, verify unchanged byte
predictions and freeze every new prediction before scoring. Report old,
new and full class-mean accuracy. Also report what share of wrong old
predictions were sent to the newest two classes. Read any improvement
as recoverable information at this fixed checkpoint. Finite training
and changing class-conditional representations can violate pure prior
shift, so the correction is an empirical diagnostic on this panel.
