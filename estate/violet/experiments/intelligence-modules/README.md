# Standalone intelligence modules

A checkpoint is a saved set of numerical weights. An adapter speaks the model's native language on one side and exposes a small, typed operation on the other. An XSum article can go into several summarizers. A Sudoku board can go into a board solver. A search process, a hidden vector and a natural-language summary each keep their own meaning at this boundary. [Interface contracts](core/contracts.json)

Study X-26 uses released checkpoints, the native test inputs available for each one, and independent scoring. Its leading question is whether NCM's ability to generate language gives Violet a faithful summarizer. A second question is whether a summary can preserve a small change to a Rust requirement. The published XSum benchmark and the six hand-written Rust controls answer different questions. [Frozen comparisons and decisions](protocol.md)

## Explore the Fabric map

FabricO11y v0.1.0-alpha.2 holds 314 records for 39 logical modules, controls and variants. Its 23 inventories cover the 22 released checkpoint files and one historical CRAM edit. The map has 77 pages of runtime observations for 20 modules. The rest link to their observable service boundaries, rules or historical evidence. All indexed records were read back and verified against their canonical bytes.

From the Violet repository root, run `experiments/intelligence-modules/observations/fabric-map get overview` for the live index, or replace `overview` with `ncm-xsum` for a single module. Use `find transformer.wte.weight` to search tensor names and stage bindings. The overview is Fabric row 710. Astra’s research review is row 711. [Query guide](observations/README.md) · [Study result and evidence digests](result-01.json)

The executable Rust sketch routes maze, coding, pair-ranking and forecasting requests according to the atlas results. [Composite architecture and replay](composite-architecture.md)

## Observed on this workstation

On the 16 public XSum articles the NCM adapter matched every native summary, including every decoder ID. One NCM summary out of 16 was fully supported by the visible article, against 10 for Luna Low and 16 for the lead sentence. NCM often echoed the reference wording while changing a fact. Its Sudoku checkpoint preserved every clue and exactly matched all 16 reference grids. Different training tasks under the same architectural idea yielded different capabilities. [Independent grading](evaluation/README.md)

GPT-2 and Mamba-130M ran concurrently inside one CPU worker. Their uninstrumented forward calls overlapped for 1.166 seconds and the measured worker peak was 2,024,177,664 bytes. Each model's complete output scores were bit-identical with and without the hooks on the tested prefix. GPT-2 used 512 token positions and Mamba used 517 for the same text. The full weight inventory includes stored buffers and separately serialized copies, so its element totals can exceed a model card's trainable parameter count. [Concurrent observation design](observability.md)

A second CPU cohort ran Qwen Coder and Open-dCoder together on their respective public Rust cases. Their uninstrumented forwards overlapped for 0.819 seconds. The whole worker peaked at 4,801,888,256 bytes. Qwen chose `==` and Open-dCoder chose `001` both alone and together. Hooking left scores identical within each run. Changing from isolated to paired execution introduced small numerical differences, up to 0.000021 in the recorded scores. The two cohorts demonstrate co-residency and real concurrent calculation for those pairs on CPU.

## What fits on disk

The inventory covers 14 released model bundles, 22 native weight files and 2,686 named tensors and buffers. It counted 2,202,959,186 stored elements. The native checkpoint files occupy 6,238,431,992 bytes in total. The sizes below use decimal MB. They include stored tensors and buffers. Inference also needs activations, temporary workspace, framework memory and sometimes a different precision. Use the measured worker peak when deciding what to run together. [Weight and computation map](observations/README.md)

| Released module | Weight MB | What Violet asks it to do |
| --- | ---: | --- |
| NCM XSum | 653.98 | Generate a news summary from an article prefix. |
| NCM TinyStories | 578.02 | Generate a story from a fixed random seed. |
| NCM Sudoku-Easy | 162.38 | Infer a completed grid from the clues. |
| LeWM PushT | 72.29 | Predict an observation’s future embedding from images and actions. |
| CRAM | 2.14 across three checkpoints | Score proposed puzzle states using learned energies. |
| EBR | 85.13 across three checkpoints | Score candidate states with its task-specific energy networks. |
| TRM | 49.22 across two checkpoints | Refine a puzzle prediction through repeated updates. |
| HRM Maze-Hard | 109.10 | Refine a maze solution under a bounded update schedule. |
| Open-dCoder | 1,260.37 | Score Rust repair choices using masked positions. |
| Coconut PrOntoQA | 806.63 | Produce a Boolean answer after latent reasoning steps. |
| CODI GPT-2 | 406.40 | Produce a numerical answer after compressed reasoning steps. |
| GPT-2 | 548.11 | Estimate the next-token probabilities of public news text and supply base-model controls. |
| Qwen Coder Instruct | 988.10 | Score Rust operator completions in the retained executable coding task. |
| Mamba-130M | 516.57 | Estimate next-token probabilities using a state-space model. |

For example, the stored CRAM Maze-Unique checkpoint contains 18 values. The XSum NCM bundle contains 163,436,177 stored elements across its tokenizer and generator. On a Sudoku example, the NCM generator chose among 16 codes at its first scale, progressively expanded to 89 decoder positions and used 12 deterministic selections. A negative infinity inside NCM’s stored attention mask blocks an attention connection. The inventory locates each such value at its named mask. Task scores and traces are linked at the level of the individual checkpoint. [Calculation map](observations/README.md)

## How to read a measurement

* **Adapter parity** means the native program and Violet's adapter produced the same output under matched settings. A wrong answer can have perfect parity.
* **ROUGE-L** measures how much of the reference's word sequence appears in a candidate summary, allowing words in between. The reported number is the mean F1 score multiplied by 100. One invented number can change a story while leaving most words intact. A separate auditor checked every material claim against the exact text the models saw.
* **A native result** uses the task that the model can actually perform. Scoring two supplied puzzle solutions measures discrimination. Producing a complete valid board from clues measures solving. Predicting a future image embedding measures a different skill from planning a successful action in a simulator.
* **A calculation trace** records a chosen execution on an input. Weight identities tell which checkpoint was loaded. Numbers such as norms, log losses and iteration counts require both the input and the measurement definition. [Observation protocol](observability.md)

## What the native comparisons suggest

* **Puzzle solving.** NCM and a deterministic backtracking solver each recovered all 16 published Sudoku-Easy solutions from clues. The classical solver checked uniqueness and used a median of 19 microseconds of solver time per board. This score alone provides no reason to route easy boards to the learned model. [Grader and timing boundaries](evaluation/README.md)
* **Energy scoring and refinement.** CRAM preferred the valid option on 16/16 Sudoku, 16/16 graph-coloring and 16/16 Maze-Unique pairs. EBR scored 15/16, 16/16 and 0/16 on its Sudoku, graph-coloring and Maze-Hard pairs. The two maze tasks differ. TRM’s one-to-four update comparison improved from 4/16 to 13/16 on Sudoku and from 7/16 to 14/16 on pencil puzzles. HRM’s valid Maze-Hard paths rose from 4/16 to 15/16. The energy experiments supplied two candidate solutions; the refinement experiments started from the problem. [Puzzle methods and results](puzzles/result.json)
* **Language and code.** The news summarizer preserved none of the three tested pairs of Rust requirements. In a separate experiment the learned tokenizer encoded all six Rust expressions differently. Its decoder recovered zero of the six registered behaviors at each of nine levels. The ordinary GPT-2 text tokenizer recovered their original spelling in all six cases. Distinct codes are insufficient evidence of preserved meaning. [Expression codec result](codec/result.md)
* **Latent reasoning.** CODI answered seven of 16 GSM8K questions correctly versus three with internal feedback zeroed and one for the base GPT-2 control. Four questions changed from wrong to right with feedback. On 16 PrOntoQA questions, Coconut answered all 16 correctly in both its native and zero-feedback runs. These small comparisons give CODI a reason for a fresh test and leave Coconut’s reliance on latent feedback unresolved. [Latent reasoning results](latents/results.json)
* **World prediction.** On 16 PushT expert training clips, LeWM predicted the next embedding more closely than persistence or shuffled actions on all 16. The target embeddings clustered tightly. Only two predictions placed their own episode’s target first, counting ties generously. Testing a held-out closed-loop planning task would address whether it can use actions to reach a goal. [World-model comparisons](latents/README.md)
* **Sequence prediction.** On nine 2,048-byte news prefixes, Mamba used 0.9365 bits per byte and GPT-2 used 0.9443. Lower is better. GPT-2 was faster in these respective FP32 CPU implementations. A flow-matching diagnostic independently reproduced a known two-bit probability calculation over 261 steps. It used an analytic denoiser. [Task-specific controls and results](other/README.md)

The typed interchange replay covered 45 batches, 644 replies and 36 module interfaces. In a fresh TinyStories call the story and all 128 decoder IDs matched the archive. The grid validator accepted all 48 NCM and classical Sudoku results, and the conformance sweep also exercised 15 rejection cases. [Interoperability evidence](interoperability.json)

## Run a module

The Rust library owns the port and case-ID checks. Its CLI handles files and starts operator-selected processes. Model weights, random seeds, devices and internal tensors stay with the model's own adapter. A completed batch contains exactly one validated reply for each request. Routing checks the producer's output port against the next module's input port. Grid validity checks rows, columns and boxes. The separate Sudoku grader also checks that the input clues survived.

Build the CLI on the CPU worker. Set `archive` to the private campaign path and choose a new attempt directory for each inference. Current projection and result identities are recorded alongside each run.

```sh
archive=/data/violet/public-models/module-survey-01
module=experiments/intelligence-modules
flock "$archive/cpu.lock" workflow/run-cpu -- env CARGO_TARGET_DIR="$archive/core/target" \
  cargo +1.100.0 build --offline --locked --manifest-path "$module/core/Cargo.toml" --bin violet-modules
flock "$archive/cpu.lock" workflow/run-cpu -- "$archive/core/target/debug/violet-modules" \
  invoke ncm-tinystories "$archive/public/tinystories-42.jsonl" "$archive/core/story-attempt-new" \
  -- python3 -B "$module/ncm/sandbox.py" adapter tinystories
```

When two Sudoku submissions are ready together, Violet can load the checkpoint once for both. Use the same adapter, checkpoint and arguments for every shard. Pass files in the order you want the results and give each request a unique ID across the group.

```sh
flock "$archive/cpu.lock" workflow/run-cpu -- "$archive/core/target/debug/violet-modules" \
  invoke-many ncm-sudoku-easy "$attempt" "$first_shard" "$second_shard" \
  -- python3 -B "$module/ncm/sandbox.py" adapter sudoku --batch-size 8 --threads 4
```

The attempt directory contains the combined validated predictions and a `shards.json` with the zero-based starting row and count for each submission. The runner checks the entire group before launching and publishes `predictions.jsonl` after every reply has passed validation. TinyStories supports the same operation with `ncm-tinystories` and `adapter tinystories`. Each story keeps its own random seed and generates individually with the shared checkpoint. GPT-2 and Mamba use the native text runner’s `--batch-size` on their public likelihood task. [CPU batching protocol](../inference-cpu/protocol.md) · [Text runner](other/README.md)

## Coordinate two modules on one question

The pure Rust core describes an inference request and waits for typed replies. A shell owns the processes, model weights and resource limits. The current coordinator can pair distinct modules that both answer a Rust operator question or both answer a PrOntoQA Boolean question. Other native ports already represent state predictions and energy comparisons. Combining those operations requires a policy that relates their distinct inputs and outputs. [Core and state transitions](core/src/coordination.rs)

The Rust study pairs Qwen’s next-token answer with Open-dCoder’s reconstruction of a masked operator. From the repository root, pass a trusted plan, a newline-delimited batch of typed cases, and a fresh output directory to the built binary.

```sh
violet-modules coordinate experiments/composite/operator-critic/plan.json CASES.jsonl NEW_DIR
```

The core makes both inference requests available together. This shell runs them successively within one worker. Each adapter gets its own copy of the cases, and each reply is matched by case ID. The default policy, `on_disagreement`, accepts matching answers with an `agreement` origin. Conflicts generate an `evidence-requests.jsonl` containing the original question and the proposed answers. With `"evidence_policy": "every_case"`, even a shared answer needs a check. Both models chose the same wrong operator twice in the Rust study. In case Rust/103, both chose subtraction in the midpoint calculation. For endpoints 4 and 8, that gives 2 where the requested average is 6. [Study decision](../composite/operator-critic/decision.md) · [Independent readback of the live run](../composite/operator-critic/runtime-result.json)

An optional `evidence` endpoint in the plan names the independent evaluator and gives its executable and arguments. The shell appends the endpoint name, the requests file and a new output path, just as it does for a model. The evaluator writes `verdicts.jsonl` there with each case ID and a pass/fail for each requested candidate. Exactly one passing candidate earns a decision with the evaluator’s name. Cases with missing evidence, zero passing candidates, or several passing candidates stay open. Model outputs, requests and the event journal remain in the attempt directory. A successful run writes `decisions.jsonl` in the original case order. Use only plans from a trusted operator because their commands execute locally.

The [runnable Rust addition example](../composite/operator-critic/example/README.md) shows how to bind a test runner to the same core. The caller supplies the expected behavior, and the evaluator compiles and executes the proposed operator.
