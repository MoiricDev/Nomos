# X-26 Rust expression codec result

GPT-2 byte-level BPE round-tripped all six source expressions exactly. Each used three GPT-2 IDs and 45 right-pad positions, with zero inserted EOS tokens. The learned XSum codec assigned distinct full code sequences to all 15 pairs, including both behavior-equivalent rewrites. Its native argmax decoder recovered 0/6 exact bytes and 0/6 fixture behaviors at each of the nine cumulative levels. [Frozen method](README.md)

| Source | Finest decoded text | Behavior preserved |
| --- | --- | --- |
| `x > 0` | `x fetch 0 "...` | No |
| `0 < x` | `0 gained x...` | No |
| `x >= 0` | `x Mars 0x` | No |
| `x + y` | `x...` | No |
| `y + x` | `y + x.` | No |
| `x - y` | ` - - the 4.` | No |

The Rust oracle evaluated all 81 points per case. The two equivalent pairs had zero disagreements. `x >= 0` differed from each strict comparison on nine inputs. Subtraction differed from each addition spelling on 72 inputs, including `(0, 1)` after agreement on all four setup examples with `y = 0`.

The only equal single-level code vectors occurred at width 6 for `x + y` and `x - y`. The width-4 codes had already distinguished those inputs, so the cumulative codes remained different. The width-6 cumulative decoder produced the same token IDs and a single quotation mark for `y + x` and `x - y`, even though their cumulative codes differed. The six finest decoded ID sequences and texts were distinct. Every decoder ID was in the configured GPT-2 vocabulary.

The results establish code separability for this fixed set and failure to recover a known fixture behavior under the release decoder and registered recognition rule. The rule accepts token-spacing differences and requires a complete fixture expression. For example, the trailing period in `y + x.` makes it unrecognized. These six out-of-domain inputs do not resolve whether a different readout could recover their behavior.

## Execution and evidence

The source-only CPU sandbox used Torch 2.8.0+cpu, float32, batch one and four Torch threads. The full worker finished in 16.144 seconds at 818,622,464 bytes peak memory, with zero cgroup OOM events. Torch logged processor-information and NNPACK initialization warnings. The worker produced all six outputs and exited successfully. In-process setup took 1,302 ms, and the six input and encode phases and all-level decode phases totaled 179 ms and 552 ms respectively.

The source revision is `f141c680ade8575fc3d5ba021b3f952afb908ef1`. The archive is `/data/violet/public-models/module-survey-01/codec`.

| Artifact | SHA-256 |
| --- | --- |
| `preregistered.sha256` | `a2581008bb53d571fa532f01ca04efa292dfd6a4e5fc09bd9eee75d2d5da2d85` |
| `public.tsv` | `dc580ba40845836aafa647fc3b944d9e5de034b86594ce8be7adfaee59e3e63e` |
| `behavior-frozen.json` | `3576d343aa7e65c43e9a468b4d9bd7ef3cd77364595a5a74e503d3ad15875eae` |
| `native-01.lock.json` | `3c38541584ef6b3810b79c8fa127d313bd9729acd96c5c00944daf45edb77232` |
| `native-01/raw.json` | `a984861237a9120a52e7aa0e386b3a2e00766c91150d2aab5235a6ee0dc521af` |
| `result.json` | `4b9b24cff54b81748686eb65d33e6ef12d87aecd98bb003c1ce72d94b3c7c47c` |
| `run-01.worker.json` | `c8943dbb6c74ea048748cbc2e0132c1c381ed0daf6f9e3fad4d05103d8530f14` |
