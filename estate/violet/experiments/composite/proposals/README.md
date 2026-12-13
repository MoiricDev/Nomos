# Typed Rust proposal comparison

Each public request supplies an X-16 template, typed binary choices and four examples. All proposals are distinct binary masks in the case's listed slot order. The runner sends one case at a time to an offline candidate and freezes one JSONL row per attempted arm and case. Each row records the opaque ID, arm, ordered pool and elapsed milliseconds. The first mask is the selected patch.

| Source | Proposal order |
| --- | --- |
| Grammar | Enumerate the typed masks. Sort by public-example failures, a fixed token complexity penalty and the canonical digest tie break. |
| CommitPackFT retrieval | Rank masks by summed slot log probabilities from licensed Rust edits. Retrieve counts for added token contexts using both neighbors, each neighbor and the whole index, with additive smoothing. Public failures and the canonical tie break resolve equal sums. |
| Open-dCoder 0.5B | Apply the pinned diffusion checkpoint once to a prompt containing the public template, choices and examples. Keep the two permitted digit logits per masked position and rank typed masks by the sum of their logits. The canonical digest breaks model ties. |
| Full reference | Supply every typed mask to the selector. |

Each single-source arm receives eight proposals. A mixed arm receives the union of the first four masks from each source. Overlap can leave fewer than eight distinct masks. The selector receives the masks after deduplication. The public selector ranks by four-example failure count and the X-16 canonical digest tie break. The fixed-order ablation uses a separate seeded digest and tests selection on the same pool. The unary selector uses the original X-16 model at seed 11 and ridge 0.01 and filters its ranking to the same pool. The 32 cases are drawn from its prior development release, so comparisons with this configuration describe development behavior.

CommitPackFT scopes the index to the pinned Rust shard and an explicit permissive license allowlist. The index uses counts of normalized token contexts that increase from old to new content after exact edit deduplication. No repository content is copied into its runtime artifact. The Open-dCoder adapter uses FP32, CPU and six Torch threads. It applies upstream bidirectional attention and the diffusion next-token shift with a typed two-token output restriction. The adapter skips an import-time documentation decorator because the upstream forward method has no docstring. It supplies PyTorch scaled dot-product attention with the checkpoint's grouped query layout and call signature. The benchmark measures this one-step typed adapter.

## Reproduce

Use a private staging directory and the single-worker lock for any command that invokes the Fedora worker. The Rust build requires the locked dependencies and Rust 1.100.0. Stage the `src` directory and the X-16 `src/{case,features,model}.rs` modules under their repository-relative paths. Copy this Cargo manifest and its lockfile to the staged root, and set the staged binary path to `experiments/composite/proposals/src/main.rs`. Build with the [offline candidate builder](../../local-benchmarks/candidate_build.py).

Use the [CommitPackFT Rust shard](https://huggingface.co/datasets/bigcode/commitpackft/tree/fc56fe33c030c6daa414c2b112c932b8eed085e6/data/rust) at revision `fc56fe33c030c6daa414c2b112c932b8eed085e6` with SHA-256 `5611f3701026acf3c43ba64da50f4f65a078e84fba56e2bf313e8f2996b0cc68`. Run `BINARY index SHARD INDEX RECEIPT` for the derived counts. Store the raw download and the index privately. For the diffusion arms, stage [Open-dCoder](https://huggingface.co/fredzzp/open-dcoder-0.5B/tree/d0d86d5b99960c05258bb1f8265dd91564dbac67) and a CPython 3.12 environment built with Torch 2.8.0+cpu and Transformers 4.51.3. Verify the checkpoint files against [their manifest](checkpoint.json) and use the pinned [package versions](python-resolved.txt).

```sh
flock "$campaign/worker.lock" workflow/run-cpu --receipt "$worker_receipt" -- \
  python3 -B experiments/composite/proposals/run.py "$binary" "$public" "$result" \
  --retrieval "$index" --unary "$original_unary" --checkpoint "$checkpoint" \
  --python-env "$python_env"
```

Select particular arms by repeating `--arm`. The runner starts the five-second endpoint clock when delivery begins. Startup time, endpoint time, malformed responses and timeouts are recorded separately. A timed-out case emits an empty pool. A dependency or startup failure is recorded in the run identity. The offline sandbox mounts only the matching compiled program, frozen configuration and the artifacts its arm requires, together with required runtime libraries. The case enters over standard input. Grading inputs are held outside the run.

`verify_public.py` checks frozen rows against the public projection, independently inspected public-example failure counts and the registered arm configuration. It verifies quotas, membership, ordering and ablation pool parity. Grade the frozen `candidate.jsonl` separately.

## Matched-size training comparison

`BINARY diversify ORIGINAL OTHER OUTPUT RECEIPT` forms 512 rows from the two disjoint X-16 training releases using public structural features alone. It preserves the original counts per slot width. Diminishing returns favor low-frequency kinds, depths, parent contexts and alternative pairs. The receipt records selected source counts and available feature diversity. The label records travel with the selected cases and do not enter the sampling objective. Fit the same unary selector on both 512-row inputs with seed 11 and ridge 0.01 using the isolated candidate fitter. Evaluate both selectors on the same frozen proposal configurations. These development releases provide feasibility and diagnosis.

For a positive fit control, use `reselect.py tiny-inputs` to create one synthetic training root with a public tie. Fit the unary selector and run the `public-full` and `unary-full` arms on that root. Use `reselect.py tiny-check` to verify the known change in the first mask.

Run `unary-full` on each 16-case development block for both trained models. Give `reselect.py reselect` one `--block FROZEN_PROPOSALS ORIGINAL_RANKINGS DIVERSE_RANKINGS` argument for each block. The tool checks the fresh original fit against the prior frozen `grammar-8-unary` predictions and saves both rankings restricted to the identical eight grammar proposals. The supplemental elapsed time measures the full unary ranking. The proposal generation cost was measured in the primary study.

## Source attribution

Use `run.py --source-quota-replay --arm grammar-4 --arm retrieval-4 --arm opendcoder-4` with the original public inputs and artifacts to reproduce the source memberships entering the mixtures. Compare the union of the two memberships with each saved mixed pool. A mask in both source memberships is shared. The public selector used for the replay affects only the returned order.

## Compare the first choices of two fitted selectors

Use `loss_inputs.py` with the independent results to project the two original-only passes onto the public requests and their two frozen rankings. Run `BINARY explain-losses REQUESTS ORIGINAL DIVERSE OUTPUT` on that projection and the two frozen model files. The tool checks full frozen-rank parity and records the first masks, their signed features and coefficients, public failures, unary energies and canonical tie order. Keep per-case explanation rows in the private evidence archive.
