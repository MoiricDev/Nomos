# Same-input Codex Luna Low claim comparison

The local Qwen comparison yielded zero grounded claims even when
creator captions made all eight original claims answerable. Test
whether the existing interface can carry grounded claims with a
different autoregressive model. Reuse every archived prompt from
both evidence lanes and both output formats. The resulting 60 calls
cover eight premises and seven paired evidence-removal controls.
[Local comparison](claim-sources-result.md)

## Freeze and dispatch

Require byte equality with the sealed local request book and the
prompt hashes recorded by Qwen. Reconstruct the prompts from the
same candidate inputs to check that the archived request book
actually contains those four lanes. Give each hosted call exactly
its own local prompt. Keep episode IDs, reference claims, grades,
alternate evidence and the comparison's earlier outcome outside
the provider request.

Use `gpt-6-luna` at `low` through the pinned Codex CLI transport,
with one ephemeral session per request and tools and search
disabled. Reserve all calls before dispatch and retain unavailable
calls in the matrix. Use the existing one-attempt policy and the
prebound independent scoring contract. Keep the raw responses
sealed before review. This matches prompt bytes across the two
systems. The hosted session uses a different runtime and a 4,096
byte response cap, while local Qwen had a 160-token generation cap.

## Score and interpret

Use the original parser, exact literal binder, strict typed
requirements and reference claims. First review semantic support
with the shown evidence and parsed proposal, without labels for
model, lane, or method. Review the cited words separately and
require both evidence identity and support when crediting cited
claims. Report unavailable results, malformed outputs, formal
validity, supported claims and failures to abstain on the original
denominators. Count comparison gains per original premise and
source. Treat evidence-removal siblings as controls within the same
premise rather than as independent evidence.

A grounded Luna result on unchanged input establishes that this
interface can carry a claim under the tested hosted configuration.
Cited gains require verified quoted words as well as correct
typed answers. The comparison diagnoses the local failure on a
reused cohort. Automatic admission requires fresh evaluation.
