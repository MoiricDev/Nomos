# X-15 independent development score replay

For the frozen development result SHA-256 `475e93dc1e01f35c8364620d3cd9ed943edd14fdab7a7ac090e0c57ea26ec254`, the independent replayer checked the complete seed-11 grid and controls, six step diagnostics, 20 inference groups and 5,120 assigned predictions. It verified prediction and timing digests, case membership, fit and model bindings, accepted-output types, 100 ms deadline accounting, per-root and stratum accuracy, pair accuracy, and grid/control selection against the recorded scores. All records were accepted within the deadline.

The registered shared grid selects width 16 and learning rate 0.003; the independently trained single-forward control selects 0.001. The strongest learned control is synchronous recurrence. Alternating correctly answered 236 of 256 cases (0.921875), versus 237 of 256 (0.92578125) for synchronous, a paired point difference of −0.00390625. The required 0.05 development lift is absent. This is a development stop: no confirmation data was generated or opened.

These checks replay recorded predictions and their artifact locks; they do not independently reproduce training or evaluate an untouched confirmation set. The separate graph projection audit records the verified input construction properties and its limitations.
