# Text8 Edit Flow

Marten Lienen’s released 180,408,323-parameter Text8 model ranks edits with a
time-conditioned Llama backbone. It estimates insertion, substitution and
deletion rates and uses two symbol heads to choose inserted or substituted
tokens. The release implements the variable-length discrete flow matching
method of Havasi et al. This qualification supplements X-27's frozen panel.
[Study](https://proceedings.nips.cc/paper_files/paper/2025/hash/cb43f46154e750746602faaffd65fbbb-Abstract-Conference.html) ·
[MIT source](https://github.com/martenlienen/edit-flows/tree/8ca7a94f3b978d160fc21db7d676df9d7763a87b) ·
[MIT checkpoint](https://huggingface.co/martenlienen/edit-flows/tree/52495c170d6107825bc6e2a8d29e113006d47789) ·
[Text8 archive](https://mattmahoney.net/dc/text8.zip)

## Held-out edit recovery

Each of 18 Text8 sequences from the author's test split received one synthetic
corruption. The candidate saw only the altered sequence and ranked 258,566 to
262,654 legal edits per case at flow time 0.95. An offline Rust grader applied
the frozen edits to the altered sequence and checked exact token restoration.
The bigram control used the same action pool and fitted its transition counts
on the first 240 training chunks. [Protocol](protocol.md)

| Arm | Exact top 1 | Exact top 5 | Correct edit type at rank 1 |
| --- | ---: | ---: | ---: |
| Released EMA | 11/18 | 15/18 | 15/18 |
| Training-only bigram | 4/18 | 6/18 | 6/18 |
| Insertion and deletion rate rows swapped | 5/18 | 6/18 | 6/18 |
| Unchanged input | 0/18 | | |

The released model restored 2/6 insertion, 5/6 substitution and 4/6 deletion
cases at rank 1. Eight cases were correct only for the model and one was
correct only for the bigram control. These counts describe one small,
single-edit panel at one flow time.

Swapping rows 0 and 2 of the final rate head exchanged insertion and deletion
log rates within `1.91e-6` and left the token logits equal. Neither
length-changing operation recovered a case in the top five after the swap.
The substitution recovery counts stayed the same. Restoring the two parameter
tensors restored all evaluated outputs bit for bit. The separate native
100-step sample grew from 100 to 129 tokens, with 25 changes in length. The
sampler proposed 29 insertion, 117 substitution and one deletion mask.
[Result and evidence hashes](result.json) · [Atlas record](module.json) ·
[EMA tensor manifest](tensors.json)

## Reproduce

Stage the source checkout as `upstream/`, the pinned checkpoint as
`text8.ckpt`, and the corpus as `text8.zip` under the local archive. The
runner checks both files' sizes and hashes and verifies the upstream revision.
Use the archived `runtime.requirements.txt` with CPython 3.12 and PyTorch
2.13.0 CPU. Install Rust 1.100.0 for the independent grader. From the
repository root, choose a fresh run ID.

```bash
archive=/data/violet/public-models/capability-atlas-01/editflow
run=text8-replay-01
flock /data/violet/public-models/module-survey-01/cpu.lock \
  workflow/run-cpu --receipt "$archive/$run.worker.json" -- \
  timeout --kill-after=5 250 python3 -B \
  experiments/capability-atlas/editflow/run_editflow.py "$archive" "$archive/$run"
```
