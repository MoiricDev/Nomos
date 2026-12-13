# H1 second development candidate

## Visible regression

| Source-native visible development input | Flat off | Flat on | Structured off | Structured on | General control |
|---|---:|---:|---:|---:|---:|
| ConceptARC, 16 tasks | 0/16 | 4/16 | 0/16 | 4/16 | 0/16 |
| COGS, 84 official development sentences | 82/84 | 84/84 | 82/84 | 84/84 | 82/84 |

The enabled ARC search produced 12/48 correct grids, 11 abstentions and one
invalid program execution per serialization. Its complete-task rate was 4/16.
Both source and transformed targets were correct for 4/16 palette pairs and
3/16 horizontal-reversal pairs. It retained the generated no-op and changed-rule
pair. COGS repaired all 12 visible passive-recipient omissions and achieved
84/84 exact with both serializers. It passed the passive, argument-swap and
whitespace controls. The complete status record contains 1,105 attempted
calls, 1,028 answers, 71 abstentions and six invalid programs. All 663
direct/control outputs across the two tasks and their variants reproduced the
first version's status, predictions and program payloads exactly.
[Visible regression results](visible-results.json)

These roots informed the second candidate. The visible regression took
145.868 seconds at 29,032,448 peak bytes. The trained lexical artifact and
scorer match the first version. The executable is pinned at
`4d1b792cb2ad9e0b48b49183e0b3793b82601844`, with binary SHA-256
`b2556798a69844f7986a7f09443cceba5495bd57cc8e274b41f4c130e5a34128`.
The visible request SHA-256 is
`21edfb33b21ebafd51a7ba02349af47b91469f9840116922f1e5612a4de4ffef`.
The prediction SHA-256 is
`411c25700c11c51f74576ba68c1a48bdc60b83783e72db40e4a3b9d13b5ee829`.
The receipt SHA-256 is
`81db0c162e3703cf075971d134ec4ed9d697de196cb843b45481149a9572bdaf`.

## Retained infrastructure attempts

The first Rust 1.100 build failed because vertical tiling called a slice
operation requiring `Copy` rows. The corrected executable clones the rows in
the same order. The failed build preceded inference and is archived with
receipt SHA-256
`488a1e30fed78aa3d25256acd24188a77bb83b3d2f9bbca04492525d31af0bb8`.

The first fresh manifest delivered an object wrapper around the three flat
COGS arms' sentence strings. That document shape fell outside the frozen
candidate contract and caused 252 mechanical abstentions. No grade was
opened. The entire first paired fresh attempt is unavailable for selection.
The unavailable request digest is
`c070f0e59846defab05b973a372d2a4a8efd049f5782aaabb8384122f1fc8c44`.
The retained prediction digest is
`3553df0de974f183f2d05102a2300a59c4da30120d78135366df332a74f09b9b`.
The answer-free projection checker validates all paired representations and
rejects that wrapper before candidate execution.

## Matched fresh development and version selection

The independent correction removed only 252 wrappers. All 500 case IDs,
order and underlying evidence were retained. The corrected request SHA-256
is `2dc4a029eb1775546fbb5bb32f65a6fbac009cab7dacde0e224265e532cef1b1`.
Both frozen executables received this exact frame under the same runner.
The 100 roots had no exact development, reserved or confirmation root
overlap within the custodian's source audit. The concept and grammar
families recur across source splits.

| Fresh public input | R1 enabled | R2 enabled | Disabled in both | General control in both |
|---|---:|---:|---:|---:|
| ConceptARC, exact completion of three grids | 0/16 | 1/16 | 0/16 | 0/16 |
| COGS, exact logical form | 70/84 | 84/84 | 77/84 | 77/84 |

The two serializers gave the same native scores. The enabled operator
abstained on 16 and 15 ConceptARC tasks respectively, and 14 and zero COGS
sentences. Both versions completed the 500-call matrix. The 300 matched
control payloads were equal. Worker times were 75.227 seconds (r1) and 75.228
seconds (r2). All predictions were frozen before independent scoring.
[First candidate](fresh-r1-results.json) · [Second candidate](fresh-r2-results.json)

The pre-score rule weights ARC and COGS domain scores equally, with the common
CoGenT contribution cancelling in the comparison. R2 was selected at 17/32
versus 5/12, in the same direction for both representations. The
[selected identity](selected-identity.json) has SHA-256
`c9a49882e8cae604d83065d39de194d4f727ba9565cb2f7d580bb101e6384692`.
The r1 and r2 prediction digests are
`2ea41a13acec98e0d57228b8b327bc46ca9ea593df7e828d7ea60b6343e55302` and
`037585b3110722c808873b4f21a2aa3800dc473767154f0a0e964a8f85cdbd86`.
The initial malformed projection stayed outside selection.
