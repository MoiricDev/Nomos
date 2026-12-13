# Luna Low recovered grounded claims from the same video prompts

Codex Luna Low received all 60 prompts from the earlier local
Qwen comparison byte for byte. The three-film cohort had eight
original premises and seven evidence-removal controls. Each case
ran across native speech and creator captions, with free typed
answers and typed answers accompanied by exact quotes. All
60 hosted requests returned a response. [Protocol](claim-luna-protocol.md)

| Evidence | Qwen free | Luna Low free | Qwen with quote | Luna Low with quote |
| --- | ---: | ---: | ---: | ---: |
| Native speech | 0/8 | 5/8 | 0/8 | 2/8 |
| Creator captions | 0/8 | 6/8 | 0/8 | 0/8 |
| Both evidence lanes | 0/16 | 11/16 | 0/16 | 2/16 |

Six native inputs and all eight caption inputs fully expressed
their intended claims. Within these complete inputs, Luna's free
answers grounded 5/6 and 6/8 respectively. The 16 combined slots
share the same eight underlying premises. This result establishes
that the typed interface can carry grounded claims under the tested
hosted configuration. It compares runtimes as well as models and
uses a cohort already exposed in the Qwen study.

## Exact words and sufficient evidence

The blinded reviewer found that 18 of Luna's 20 parsed proposals
were supported by the evidence shown and that 15 matched the
frozen reference claim. Admission also required strict typing and,
in the quote route, a complete supporting quotation. All seven
submitted quotations bound to exact source text. Only two contained
enough context to support the whole claim.

Within evidence lanes, the quote route lost nine grounded originals
relative to the free route, won zero, and tied seven. With evidence
removed, Luna returned something other than abstention in 1/14 free
and 2/14 quote-route slots, including malformed responses. The
matched local counts were 10/14 and 1/14 respectively. This keeps
abstention behavior visible alongside the grounded scores.

**Keep extraction and evidence verification as separate stages.**
Use Luna Low as the hosted reference for this task. Retain exact
literal binding to prove the cited words exist, and require separate
support for the subject, units, and conditions before committing a
claim. This reused-panel result supports a fresh qualification trial.

The bounded hosted dispatch took 158.27 seconds with a median call
wall time of 2.552 seconds. The provider reported 721,392 total
input tokens including 314,496 cached input tokens, with 943 output
tokens. Those counts describe the hosted session. The local
checkpoint reported 20,082 input tokens and 1,727 generated tokens
under its own tokenizer and inference boundary. Fabric011y rows
2382 and 2383 bind the hosted responses and independent grade.
[Aggregate and artifact pins](claim-luna-result.json)

The follow-up selected report passages separately from the
typed claim and measured support as the context budget changed.
[Evidence selection study](evidence-selection-result.md)
