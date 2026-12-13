# Select complete evidence within a known source

The hosted video comparison found that only two of seven literal
quotations contained enough context to support their complete claims.
Test whether a separate selector improves the evidence packet by
spending its budget on complementary sentences. Give each method
the same claim and the same already identified abstract or report
bundle. Return original sentence indices under budgets of one
through four. Automatic admission requires an independent judgment
of the claim's meaning. [Hosted diagnostic](claim-luna-result.md)

## Public development benchmark

Use the publisher's SciFact archive and sentence boundaries. Each
annotated claim and evidence abstract pair contributes a case.
The evaluator credits selection only when it contains every
sentence of at least one published rationale set. An abstract can
supply a rationale supporting or contradicting the claim. Treat
both as successful evidence retrieval and display them separately.
Keep the cases that are impossible under smaller budgets visible.
The evidence locator cannot see the labels or rationale sets.
[SciFact paper](https://aclanthology.org/2020.emnlp-main.609/) ·
[Dataset and rationale schema](https://github.com/allenai/scifact/blob/master/doc/data.md)

The official training split selects parameters. Exclude from it any
paper cited or annotated in the official development split, and any
claim with the same normalized wording as a held claim. Use the
publisher's labeled development split once as the study holdout.
Training and testing own separate candidate projections and keys.
The primary endpoint is complete annotated rationale coverage under
three selected sentences. This isolates the sentence-selection
part of the publisher's abstract-level cutoff. [SciFact evaluation](https://github.com/allenai/scifact/blob/master/doc/evaluation.md)

## Methods and calibration

- **BM25** returns the individually highest-scored sentences.
- **Contiguous window** returns the length-limited consecutive
  sentences with the largest sum of the same BM25 scores. It
  preserves nearby context when evidence is local.
- **Distinct term coverage** repeatedly selects the sentence with
  the highest weighted count of newly covered claim terms plus
  its BM25 relevance multiplied by the selected coefficient.

Every method uses the same Unicode alphanumeric segmentation,
lowercasing and within-document inverse-frequency weights. Earlier
sentence indices break ties. Use BM25 with k1 of 1.2 and b of 0.75.
All methods receive the same sentence count. Report actual text
bytes separately. The distinct term objective has diminishing
returns because each covered term contributes its weight once.
Greedy selection guarantees at least 1 − (1 − 1/k)^k of the
optimal value of that lexical objective for k sentences. Evidence
support remains a separate measurement.

Select the coverage relevance coefficient from 0.25, 0.50, 1.00
and 2.00 by the best training result at three sentences. Resolve
ties in the order 1.00, 0.50, 0.25, 2.00. Name the stronger
training control at the same budget and prefer BM25 if tied.
Freeze both choices before seeing the held results. Run only the
frozen coverage coefficient and the two fixed controls on held data.

The development screen advances coverage if it gains at least
three absolute percentage points over the stronger training
control, the paired 95% lower bound is positive, the multi-sentence
stratum has a nonnegative point difference, and the singleton
stratum loses at most two absolute points. Bootstrap the held
claim–paper connected components to preserve repeated claims and
abstracts. Report both controls, all budgets, minimum rationale
length, polarity and text use. Report any subgroup sparsity.

## Reused video diagnostic

Project the 20 parseable claims from the sealed Luna outputs. Each
candidate sees the typed claim rendered as text and only the
original speech or caption reports available when it was proposed.
Render the fields without consulting reference answers. Run the
same frozen methods and show a reviewer the selected text under
the three-report budget without selector labels. Check whether it
supports the complete claim, before joining the original private
typed reference grade. Retain the original malformed and abstention
counts when describing cohort scope. Full source reports can be
longer than original quoted phrases. Compare the three selectors at
matched report counts and report the quotation comparison as a
context-budget diagnostic. Evidence packets on this already
exposed cohort do not qualify automatic admission.
