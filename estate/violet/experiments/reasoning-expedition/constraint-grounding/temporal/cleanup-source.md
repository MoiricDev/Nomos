# CleanUp World source for an independent language transfer test

The warehouse result applies to a controlled catalog and the
generator that produced it. The CleanUp World release from Gopalan
and colleagues provides a separate source of robot instructions and
temporal targets. The same original collection is referenced by
Lang2LTL. This intake selects the original hard-labelled pairs.
[RSS paper](https://www.roboticsproceedings.org/rss14/p67.html) ·
[Pinned dataset](https://github.com/h2r/language_datasets/tree/fcdcccb07bff64670372da00ec505a5ce103eea4/RSS_2018_Gopalan_et_al)

The two original text files aligned on all 857 rows. They contain
592 distinct exact instructions, also 592 after case and whitespace
normalization, and 15 distinct target formula spellings. One
normalized instruction is associated with more than one target
spelling. The intake did not judge those spellings for equivalence.
Before enrollment an independent reader should compare their
semantics and group exact duplicate observations. Keep synthetic
color expansions and supplemental soft labels as separate source
views.

| File | Bytes | SHA-256 |
| --- | ---: | --- |
| `hard_pc_src.txt` | 40,076 | `957a1336e7e2da8b8f758168e45b7c0c4d4e7eef1d116afafdbc7fb4b3df90fa` |
| `hard_pc_tar.txt` | 8,088 | `c42daa50e16ea33b6f4d30c83deb9c96079a726e055c52703ecf575be46b288d` |
| `readme.txt` | 441 | `5afb8bfcf7df46c5c52fd15667cf10f325c39d9b9edd195f0b880f29b6a44dcd` |

The published atom conventions and prefix grammar need their own
source adapter. The candidate view should expose only environment
names and the instruction. Freeze reference parsing separately
before choosing a held-out split and compare with a native-only
translation control and the same standalone model. Keep exact
temporal translation and simulator execution as separate endpoints.
FabricO11y record 2311 binds this intake. No model calls were used.

The held transfer comparison is complete. It scores the two Luna
conditions and native-only retrieval against the four-room
navigation subset. [Transfer results](cleanup-transfer-result.md)
