# WikiText-2 cross-source replication

Test whether the target/sham ordering observed on the XSum panel transfers
to Wikipedia article text. The signed primary contrast is sham minus zeroed
for GPT-2 and zeroed minus sham for Mamba, matching the observed directions
on XSum. The prespecified directional rule for each release is positive
byte-weighted signed difference and at least 12 of 16 paired differences
above 0.000001 bits per UTF-8 byte. Report all signs, the original scale
zeroed minus sham, baseline-to-edit changes, and restoration. Treat this
as a separate descriptive study.

The input is the [Salesforce WikiText-2 raw test parquet](https://huggingface.co/datasets/Salesforce/wikitext/resolve/b08601e04326c79dfdd32d625aee71d232d685c3/wikitext-2-raw-v1/test-00000-of-00001.parquet)
at commit `b08601e04326c79dfdd32d625aee71d232d685c3`, SHA-256
`5f1bea067869d04849c0f975a2b29c4ff47d867f484f5010ea5e861eab246d91`.
Iterate records in file order. After stripping surrounding whitespace for
heading detection only, an article starts at a full row matching
`= ([^=].*?) =`. Skip the heading row, skip empty rows before the first
nonblank body row and concatenate subsequent body rows unchanged until
the next article heading. Retain the first 16 articles with unique
headings and at least 256 body bytes. Retain their first 256 UTF-8 bytes
through the last complete codepoint. Identify inputs by zero-based
heading row index and retain only metadata and hashes in the repository.

Use the parent study's checkpoints, fixed runtime settings and exact
target, sham and restoration matrix definitions. Score the ordinary
canonical prefix in each of four states, without the early-context
rotation. Load once and warm each state on 32 BOS tokens. Use batch size
one, six intra-op threads, one inter-op thread, FP32 and no cache. A
whole model panel must fit one offline worker with a 55-second command
budget. Require original and restored matrix hash equality, the same
sham norms and edit coverage as the XSum study, and per-case restored
likelihood agreement within 0.000001 bits per byte. This replication
does not pool evidence with XSum. Benchmark membership does not certify
that either release had unseen Wikipedia material at pretraining.
