# X-31 · Grounded learning from full videos

Test whether Violet can use evidence from a complete video to answer questions, track a revision, and apply an observed rule to a different example. The earlier eclipse and color-change fixtures are development inputs. This study uses pinned inference without weight updates.

The [qualification record](qualification.md) describes source admission, replay checks and the final decision. The [machine-readable result](result.json) binds the independent grades, matched hosted comparisons and CUDA measurements.

## Source admission

The [source roster](sources.json) pins three publisher editions and the three original public YouTube releases from Veritasium, Kurzgesagt, and 3Blue1Brown. Signed-out YouTube acquisition returned full audiovisual files from all three original watch URLs. A short browser playback probe qualified a live capture route. Freeze the publisher and creator panels separately and retain local registered files with their media hashes.

## Comparison

Each film has 12 evidence questions and four paired transfer questions with two cases per pair. The answer-free roster fixes cutoff times and supporting-span withdrawals. Four local answer arms receive question only, timecoded speech, chronological flat speech plus vision, or journal state. Flat and journal arms use the same underlying observations, cutoff and output budget. The hosted Luna low comparison receives the same compact transfer packets; report its scores separately from local performance. A verified answer must be correct and its cited evidence must support the answer or the rule used to derive it. Missing, abstained and malformed answers remain visible.

The [Perception Test](https://github.com/google-deepmind/perception_test) runs as a separate native multiple-choice evaluation. Use one question per validation video selected by fixed SHA-256 order, with 16 development videos before 64 held videos, and preserve the published frame cutoffs and answer options. The official labels and episode answer keys stay with the evaluator. Candidate outputs are sealed before grading. Record score and coverage separately when an official evaluator requires complete transport.

When the journal has no admissible proposals, render exactly the flat answer prompt. This keeps the visual and speech reports, question, options, and output limit identical and isolates the addition of actual journal proposals. The [development record](qualification.md) documents why this check was added before held inference.

## Decision and reproduction

Advance the journal to a larger trial only when the publisher panel gains at least three grounded transfer answers out of 24, improves on at least two films, loses at most three correct answers among 64 native cases, and appropriately abstains in at least 75% of its originally grounded support-withdrawal cases. Apply the three-answer and two-film requirements separately before making a claim about the creator panel. Require all six scored films to close the full video round.

Use the X-30 lifecycle launcher with the private `/data/violet/x31-runs` archive. It admits one four-core worker at a time with the repository's 16 GB ceiling and a cumulative 12-hour allowance. It seals terminal output and moves owned working files into recoverable trash. Keep media, private evaluator inputs, and evidence separate. Publish bounded aggregate events through signed FabricO11y readback. Retain per-film timelines and fresh-process world-journal exports for review.

Film observations can use the reviewed [CUDA vision handoff](publisher/VISION-HANDOFF.md). It stages a sealed CPU frame projection, produces CUDA vision reports in a separate bounded attempt, and assembles the film observation archive on CPU. A GPU failure retains its evidence and uses a complete CPU vision pass against the same projection. Every comparison arm for a film receives its shared vision reports. The native held series uses the registered CPU path.

`violet-x31-decision` consumes independent aggregate grades. Each three-film panel uses a fixed array of film results and a null for an unfinished slot. A film grade gives `flat_grounded`, `journal_grounded`, `withdrawal_eligible`, and `withdrawal_abstained`. The separate native grade gives `accounted`, `flat_correct`, and `journal_correct`; a null marks pending evidence. The executable validates denominators and emits the registered decision. The [Luna manifest builder](luna_manifest.py) accepts only three eight-item transfer packets for the selected panel and binds each exact prompt for the existing isolated subscription transport.
