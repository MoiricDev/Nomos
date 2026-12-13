# SONAR native English speech screen

Run the released English speech encoder into the same frozen multilingual text decoder used in the SONAR text screen. The primary comparison is English transcription of intact and time-reversed audio against human FLEURS targets. This public discovery panel tests one source language, one released encoder, and one target language. [SONAR paper, sections 4.2 and 6](https://arxiv.org/html/2308.11466) · [Native checkpoint](https://huggingface.co/facebook/SONAR/blob/a551c586dcf4a49c8fd847de369412d556a7f2f2/fairseq2_native/sonar_speech_encoder_eng.pt)

Freeze the first recording for each of the first eight distinct sentence IDs in the original Google FLEURS US English test TSV at revision `70bb2e84b976b7e960aa89f1c648e09c59f894dd`. Keep original archive member names and row ordinals in the host manifest. Verify mono float32 WAV, 16,000 Hz, and the exact metadata frame count. The candidate receives only numbered WAV files. The matched control reverses the exact sample order within each recording, preserving the length, sample values, speakers, and references. Applying the reverse operation twice must restore every sample bit. Reopen the written control and verify the sample bytes before inference. [FLEURS reference and audio release](https://huggingface.co/datasets/google/fleurs/tree/70bb2e84b976b7e960aa89f1c648e09c59f894dd/data/en_us)

Use SONAR v0.5.0, fairseq2 0.5.2, Torch 2.8.0 CPU FP32, four Torch threads, one interop thread, and batch size two in both arms. Pass eight 1,024-element speech vectors per arm to a separate, network-isolated English text decoder execution. Use beam width five, a 96-token limit, and no sampling. Mount the existing runtime, text decoder, and tokenizer read-only. Model inputs do not include transcript metadata. [Shared text runtime](../sonar/README.md)

Freeze both predictions against modification before scoring. Report corpus WER after NFKC normalization, case folding, and replacement of nonalphanumeric code points with separators. Use the raw human transcript for the reference and apply the same normalization to each prediction. Record raw exact matches and corpus chrF++ using SacreBLEU. Also score a blank-output floor and the same intact outputs reassigned to the preceding row to detect dependence on the waveform-to-target pairing. Keep both audio and model asset hashes in the run evidence. WER can exceed 100% with insertions. The sample-order intervention changes temporal acoustics as well as word order.

The initial worker stopped during staging because the standard-library WAV reader rejects the approved archive's IEEE float format tag 3. The next attempt uses the existing SoundFile runtime and verifies exact float32 sample readback. The initial run produced no predictions.

## Native result

The repaired run verified the exact sample order controls for eight recordings lasting 76.64 seconds in total. The original FLEURS sentence IDs were 1980, 1914, 1771, 1669, 1949, 1832, 1915, and 1699. The encoder produced eight finite 1,024-value vectors per arm. The shared decoder and tokenizer matched their frozen text-screen hashes. [Run evidence](runs/native-v2/manifest.json)

| Arm | Word errors / reference words | WER | chrF++ | Exact raw transcripts |
| --- | ---: | ---: | ---: | ---: |
| Intact waveform | 23 / 160 | 14.375% | 83.059 | 0 / 8 |
| Sample-reversed waveform | 226 / 160 | 141.25% | 5.195 | 0 / 8 |
| Intact output assigned to the preceding row | 180 / 160 | 112.50% | 13.395 | 0 / 8 |
| Blank output | 160 / 160 | 100.00% | 0.000 | 0 / 8 |

The intact output incurred fewer normalized word errors than reversal or reassignment on all eight matched rows. Two intact recordings had zero normalized word errors. This public discovery slice measures English transcription and sensitivity to the supplied waveform. [Per-row word errors](runs/native-v2/grade.json)

The worker took 167.93 seconds and peaked at 8,996,597,760 host bytes. The encode subprocess took 65.33 seconds, including 6.57 seconds measured for model loading and 55.74 for forward inference. The decode subprocess took 84.89 seconds, including 7.35 seconds measured for model loading and 75.05 for inference. The combined worker recorded 547.40 CPU seconds on four physical cores.

The signed isolated FabricO11y deployment returned one complete canonical record for the terminal result. The canonical payload digest is `7c10caf10dd8595eca4c46f55bb232e21c731189b901ce32d764ba441b7bf1ce`. [Sanitized payload](runs/native-v2/fabric-payload.json) · [Verified readback](runs/native-v2/fabric-readback.json)
