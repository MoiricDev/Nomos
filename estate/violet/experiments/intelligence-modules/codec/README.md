# X-26 Rust expressions through the released XSum codec

Freeze the six typed expressions below before loading the checkpoint. This is an out-of-domain reconstruction diagnostic. It measures whether the representation distinguishes these cases and whether the fixed decoder recovers their behavior. The XSum generator and its evaluation set are outside this experiment.

| ID | Exact source bytes | Rust result |
| --- | --- | --- |
| positive | `x > 0` | bool |
| reversed_positive | `0 < x` | bool |
| inclusive | `x >= 0` | bool |
| addition | `x + y` | i32 |
| reversed_addition | `y + x` | i32 |
| subtraction | `x - y` | i32 |

Both variables are i32. Render exactly one ASCII space around the operator within each expression. The typed Rust fixture emits ordered vectors for the 81 points in `[-4,4]²`, with x as the outer loop and y as the inner loop. Record bool as 0 or 1 for serialization, retain the result type, and distinguish comparisons between unlike result types. The two designated rewrites agree on all 81 points. The inclusive comparison disagrees at the nine x=0 points. Subtraction disagrees with addition at the 72 y≠0 points, while both agree on the four qualification inputs with y=0. Run [the original Rust qualification](../../composite/qualification/semantic_controls.rs) before encoding.

Use the XSum VQ-VAE released at checkpoint revision `d342ce8aaea58830eef3b8ad473664673e41f692` and the native codec from `c70274273f489abc73832b2b98584a8483b6b203`. The pretokenizer is GPT-2 byte-level BPE at `607a30d783dfa663caf39e06633721c8d4cfcd7e`. One source goes through the native pretokenizer and then `VQVAETokenizer.encode_pre_tokenized` on CPU in eval mode at float32, batch one, four Torch threads and one interop thread. The native encode method adds no explicit EOS. It right pads with ID 50257 to 48 positions. EOS is ID 50256. Record the raw BPE IDs, all 48 input IDs, and raw codes at level widths 4, 6, 10, 14, 20, 26, 32, 40 and 48. Decode cumulative latent representations by native decoder argmax, using `VQVAE.decode` on the raw code stream for the final level. Record every decoded ID and display text with the native BPE special-token skip. Keep any IDs outside the configured GPT-2 vocabulary visible and classify those reconstructions as unrecognized.

Compare all 15 pairs by input bytes, raw and padded tokens, individual and cumulative code-level arrays, and final decoded IDs/text. The six same-type pairs are the primary contrasts. Full-code collisions between behaviorally distinct members establish representation loss on this fixture. Decoder collapse can occur with distinct codes. Count a reconstructed expression as behavior-preserving only when its lexical tokens identify a frozen case, its result type matches, and its 81-point behavior matches. The check permits whitespace between complete tokens but does not apply general Rust interpretation. Report per-level exact-byte and behavior-preserved counts and all six final displays. Distinct codes alone establish separability on this fixture.

The Bubblewrap process sees the six public sources, the probe, released codec source, codec weights, GPT-2 tokenizer and pinned runtime. Keep the typed behavior table on the host. Use a fresh output directory for each offline bounded-worker run.
