# X-14 · Harness² and symbolic GraphRAG for Violet research

**Qualification, 17 November 2026.** Advance to a bounded pilot. Violet already has typed, source-linked records and questions with independently checkable answers. The open question is whether adapting the harness adds enough value to justify repeated model calls once retrieval is strong. This is a research-workflow study relevant to Metron and FabricO11y. It tests the reliability of answers about the research corpus. Model architecture and training are outside the measurement.

## What the published evidence supports

**Harness².** Xu and colleagues hold model weights fixed, propose edits to the execution harness, probe competing edits on the same task, and compose a revised harness from the observed behavior. A second loop retains lessons across tasks. The authors report gains on three professional benchmarks, including up to 4.5 points on JobBench. That establishes a reason to test adaptation here. Its cost and benefit on a small, structured research corpus are unknown. [Paper](https://arxiv.org/abs/2610.14224v1) · [Reference implementation](https://github.com/google-research/harness2)

**Symbolic GraphRAG.** For Violet, the term means answering from explicit, typed graph relationships using declared traversal rules and passing the resulting evidence paths to a language model. The ontology-guided GraphRAG study is a close precedent because its graph is materialized before the model sees the evidence. On its own domain and evaluation, the authors report 95% citation precision against 66% for an LLM-extracted graph comparator. Transfer to Violet depends on whether its graph actually encodes the facts a question needs. [Ontology-guided neuro-symbolic GraphRAG study](https://link.springer.com/article/10.1007/s00521-026-12495-0)

## Local qualification

The snapshot has 151 nodes and 179 edges. Reading the outgoing `requires` edges for each of the 14 original experiments reproduced the direct prerequisite sets in all 14 Markdown cards, including the two empty sets. For example, X-12 requires X-09 through G-118, and X-09 requires X-02 through G-115. That path answers a transitive planning question. Whether X-02 has actually passed requires run evidence. The cards and graph came from the same import, so their agreement establishes internal consistency only. [Edges](../../source/Post-AR%20Edges.jsonl) · [Experiment plan](../../source/Post-AR%20Experiment%20Plan.md)

## Pilot and decision rule

1. **Freeze a question set and answer key.** Include direct lookups, multi-hop prerequisites, source attribution, and questions the snapshot cannot resolve, such as whether a hardware limit passed on the target. Reserve whole experiment families and paraphrases together for evaluation. Have a reviewer derive acceptable answers and supporting records from the source material before seeing model outputs.
2. **Separate the two effects.** Cross fixed versus adaptive harnesses with BM25 text retrieval versus typed graph retrieval. Give BM25 the same node and edge facts as searchable text, including record IDs. Give all four arms the same supporting documents, frozen model, questions, context limit, and total inference budget. Count probes and composition against that budget. Allow the fixed arms matched-budget retries. Run a deterministic traversal alone on graph-exact questions to measure how much a generator contributes.
3. **Constrain adaptation.** Permit changes to prompts, retrieval guidance, and working notes. Freeze tool permissions, source records, and scoring. Build persistent lessons on development tasks, freeze them for held-out evaluation, and isolate each held-out task’s temporary edits. The editor can see its trials and retrieved records. Only the independent scorer sees the answer key.
4. **Score answers and evidence together.** Count an answer as correct when its conclusion and cited records support each other, including justified abstention on unresolved questions. Report paired differences by question family, unsupported claims, incorrect abstentions, token use, calls, and wall time. Inspect whether failures arose in retrieval, interpretation, or a harness edit.
5. **Decide before expanding.** Preregister the smallest worthwhile gain and cost ceiling before scoring. Advance the combined method only if its paired improvement over the strongest single-method arm clears that margin with a 95% interval, stays within budget, and introduces no increase in unsupported claims. If the interval spans the margin, record an inconclusive result. If traversal alone resolves a class of questions exactly, retain it for that class.

## Shared-workstation sequence

Start with the two CPU retrieval baselines over a frozen projection of the same imported records. Include claim verdicts and citation IDs in both representations. Exclude local worked answers and grading material from candidate retrieval. Partition questions before adapting a harness. The new host receipt resolves hardware identity and reports an unavailable namespace readback. A passed GPU hard-cap test still lacks run evidence. Pin the corpus date when asking either question. Local GPU-backed model arms wait for X-00 and a reserved window. [Violet knowledge base](../../knowledge/README.md) · [Run order](../README.md)

## Deterministic CPU retrieval diagnostic

The [protocol](protocol.md) compares typed traversal and SQLite FTS5 BM25 over the same 357 imported records from `dc24b62` and caps both arms at eight returned records per question. A shared deterministic answerer consumes the returned records and the public structured query. Only the scorer receives the independently derived key. The development set had four cases. The v1 diagnostic had 15 cases in 11 subject families, including paraphrases. Review found worked-example overlap in the earlier baseline documentation, including the X-12 path and C-002 families. Q13 also suggests direct-versus-indirect detail beyond its Boolean key. These scores are retained as a diagnostic. Both arms used zero model calls and zero model tokens.

| V1 diagnostic measure | Typed | BM25 |
| --- | ---: | ---: |
| Correct conclusions | 15/15 | 11/15 |
| Correct conclusion with supporting evidence | 15/15 | 9/15 |
| Supported abstentions | 3 | 1 |
| Incorrect or unsupported abstentions | 0 | 6 |
| Unsupported non-abstaining answers | 0 | 0 |
| Total retrieved records | 28 | 117 |

The development score for correct conclusions with supporting evidence was 4/4 for typed retrieval and 3/4 for BM25. In v1, BM25 missed complete edge chains in four multi-hop items, two of which were paraphrases of the same question. It also produced two X-02 qualification abstentions without evidence admitted by the shared answerer. One of those searches returned the contextual G-115 prerequisite edge. The answerer required a scoped experiment node or linked limitation for an evidence-backed qualification abstention, so the edge did not suffice.

The estimate is descriptive for this frozen snapshot and structured query interface. Subject groups share a corpus and can share prerequisite records, and paraphrases remain correlated. These runs leave natural-language query parsing, answer generation, broader experiment-family transfer and harness adaptation unmeasured. [Development score](runs/retrieval-v1/development/score.json) · [Held-out score](runs/retrieval-v1/held-out/score.json)

From the repository root, reproduce development and diagnostic runs in series.

```bash
root=$PWD
out=$(mktemp -d)
"$root/workflow/run-cpu" --receipt "$out/dev-worker.json" -- \
    "$root/experiments/X-14/run-pilot" development "$out/development"
"$root/workflow/run-cpu" --receipt "$out/held-worker.json" -- \
    "$root/experiments/X-14/run-pilot" held-out "$out/held-out"
```

The [run artifacts](runs/retrieval-v1) include worker receipts, input hashes, per-case retrieved evidence IDs, timings and family-level paired scores. The measured [development](runs/retrieval-v1/development/worker.json) and [held-out](runs/retrieval-v1/held-out/worker.json) worker runs took about 0.21 seconds each on this workstation, including both retrieval arms and scoring.

## Fresh locked validation

The [v2 follow-up](validation/protocol.md) uses ten fresh cases from eight primary-subject families and the byte-identical retrieval implementation. The reviewer excluded worked examples and earlier primary subjects, grouped paraphrases, and froze the new questions and key before any v2 candidate execution. The stronger scorer checks complete direct lists, complete simple paths, and exact approved claim or attribution citations. Regression tests exercised valid alternatives, wrong and padded citations, context-only abstentions, and separate reporting of abstention correctness and evidence support.

| V2 measure | Typed | BM25 |
| --- | ---: | ---: |
| Correct conclusions | 10/10 | 6/10 |
| Correct conclusion with supporting evidence | 8/10 | 4/10 |
| Correct abstention conclusions | 2 | 2 |
| Incorrect abstention conclusions | 0 | 3 |
| Evidence-backed abstentions | 0 | 0 |
| Unsupported abstentions | 2 | 5 |
| Unsupported non-abstaining answers | 0 | 1 |
| Total retrieved records | 21 | 80 |

BM25 missed three complete paths, including two paraphrases of one question, and returned one incomplete direct prerequisite list. Both methods correctly abstained on the two qualification questions. Those abstentions lack an exhaustive search witness, so the strict scorer withheld evidence credit. The fixed answerer always abstains on qualification queries, and this snapshot provides no positive pass receipt to challenge that behavior. The shared structured query leaves natural-language interpretation outside the measurement. These small descriptive results do not establish a general retrieval advantage or justify advancing the adaptive harness. [Canonical V2 score](runs/validation-v2-report-schema-2/score.json) · [Reporting revision](runs/validation-v2-report-schema-2/README.md) · [Independent verification](validation/sealed/verification.md)

Run `experiments/X-14/run-pilot validation NEW_OUTPUT_DIR` through the CPU wrapper to reproduce the v2 result. The [independent replay](../X-02/terra/reproduction.md) regenerates the corpus, diagnostic and validation outputs and checks them against the independent audit.
