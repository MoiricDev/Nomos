# Released Diffusion-LM on corrupted E2E sentences

Use the authors’ E2E 16-dimensional, seed-102 EMA at training step 200,000.
The author links the generator folder from the [release
thread](https://github.com/XiangLi1999/Diffusion-LM/issues/41#issuecomment-1320825840).
The checkpoint is `ema_0.9999_200000.pt`, 348,665,883 bytes. Its attached
configuration specifies clean-state prediction, 2,000 square-root steps
and scaled timesteps. The upstream [repository
revision](https://github.com/XiangLi1999/Diffusion-LM/tree/759889d58ef38e2eed41a8c34db8032e072826f4)
includes the E2E test split and POS control targets.

From the E2E test file in row order, select the first usable reference for
each of eight distinct restaurant names. Use the author's blank English
spaCy tokenizer interface with a locally staged 3.8.11 build. Keep only rows
with 8 to 40 non-space tokens and no out-of-vocabulary tokens. Preserve case,
add the released START/END IDs, and pad to 64 positions. Generate fresh
Gaussian corruption once at training timestep 256 with CPU generator seed
0, using the upstream forward schedule and the frozen embedding table.
Store only the corrupted tensor in the candidate projection. Seal the eight
reference sequences and their source row indices for a separate grader.

Use the upstream model and diffusion code. Run on CPU in float32 with a local
BERT configuration and eager Encoder from Transformers 4.51.3. One import for
unused experimental architectures is removed from the staged model module
because its legacy utility imports are incompatible. The executed forward
body, weights and diffusion formulas retain their upstream content.

Compare seventeen deterministic DDIM evaluations at original indices
256, 240, …, 0, to direct decoding of the same noisy inputs and to one
native clean-state estimate at index 256. Use the upstream square-root beta
schedule respaced to those retained indices and nearest-embedding rounding
at DDIM steps. Use the same released linear token head for final decoding in
every arm. Report exact entire lexical sequence and exact token accuracy,
excluding START, END and padding from scoring. A whole-sentence win counts
only if all canonical lexical IDs match their reference. No candidate sees
that reference. Improvement over direct decoding supports denoising of the
frozen corruption condition. The one-step comparator tests whether the extra
evaluations pay off on this cohort. Training exposure and portability of
this one noise level remain unknown.

Use the shared lock, four physical cores and 180 seconds for the native
paired run; grade separately within 30 seconds. No tuning or changed noise
level after observing results.

Classifier-guided control is a distinct unavailable row. The release folder
contains the generator, vocabulary and training records. The code expects a
separate local classifier trained by a special branch. The author [directs
users to train it](https://github.com/XiangLi1999/Diffusion-LM/issues/46#issuecomment-1320822484).
Access to public control targets does not establish access to the guidance
checkpoint or to the original fluency teacher. This pilot measures
unguided recovery of corrupted E2E references.
