# Better speech evidence still yielded zero grounded typed claims

The follow-up held the Qwen2.5-1.5B-Instruct checkpoint and subject
fixed while changing the evidence and response request. Eight
fresh premises came from the pinned Veritasium, Kurzgesagt and
3Blue1Brown editions. Seven companion controls withheld supporting
evidence. Each of the 15 cases ran in four routes. [Frozen protocol](claim-sources-protocol.md)

Independent reviewers agreed before inference that creator
captions stated all eight original claims. Native SONAR reports
gave complete support for six and left two materially ambiguous.
Each premise required a typed claim, including units or explicit
conditions where applicable.

| Evidence and response request | Parsed proposals across 15 cases | Grounded original claims out of 8 |
| --- | ---: | ---: |
| Native speech, free typed response | 9 | 0 |
| Creator captions, free typed response | 11 | 0 |
| Native speech, typed response with a verbatim citation | 0 | 0 |
| Creator captions, typed response with a verbatim citation | 0 | 0 |

The blinded reviewer found that none of the 20 parsed proposals
was supported by its presented evidence. Only two proposals
also satisfied the strict typed schema. Sixteen proposed the wrong
kind of claim, including two that also changed a condition or unit.
Using captions made two more premises fully answerable. The tested
decoder and typed interface still failed to preserve the facts.
These observations concern the pinned checkpoint and this speech cohort.

After evidence was removed, the free routes returned something
other than an abstention in 10 of 14 lane outcomes, compared
with one of 14 for the citation routes. These counts include
malformed outputs. The independent review credited zero
false grounded admissions.

## Where the citation approach failed

In the 30 calls asking for a typed response and exact quotations
together, 18 returned JSON null and 12 were malformed. The
post-seal audit found five wrong wrapper shapes and seven invalid
JSON responses. Four of the seven hit the token cap and three
ended below it. No output reached literal citation binding.
Separate deterministic controls verified that the Rust binder
can locate exact UTF-8 ranges and preserve the distinction
between a bound citation and a supported claim.

The registered advancement gate failed. Keep creator captions
as a complementary source of speech evidence and retain literal
binding as a mechanical check. Retire the tested request for a
complete typed claim and copied quotation in one response. If
claim extraction reopens, test the extraction interface on a
public development set before using a fresh held cohort. A
separate bounded proposal that selects already indexed evidence
would reduce the amount of structured text the model must
generate. The current result leaves that approach untested.

## Reproducibility and resource use

The pinned offline run delivered 60 responses in five process
batches. The four-physical-core worker used 599.74 seconds at
9.86 GB peak host memory, including batch startup. The short
Fourier observation added three SONAR speech reports for the
conditional rule trial. Intermediate audio, build directories
and embeddings were temporary. Fabric011y rows 2372–2379 cover
archive replay, preparation, checks and the sealed candidate
outputs and grade. [Archive audit](claim-boundary-result.md) ·
[Sealed aggregate evidence](claim-sources-result.json)

The exact same 60 prompts later produced grounded claims under
the hosted Codex Luna Low configuration. [Matched hosted comparison](claim-luna-result.md)
