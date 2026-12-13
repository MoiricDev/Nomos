# Compare native assistance on CleanUp World navigation

Use the independently published CleanUp World hard-labelled data to
test whether native phrase markings help outside the warehouse
generator. The four mapped room predicates, original text, and task
grammar form the common interface. The temporal endpoint measures
agreement with the published annotation. Human intent and simulator
reachability are separate endpoints.
[Pinned source and intake](cleanup-source.md)

## Eligible instructions and frozen split

Parse the released prefix targets by arity, with explicit atomic names.
Read `R`, `B`, `C`, and `Y` as red, blue, green, and yellow room
occupancy. Keep the manipulation targets involving `X` or `Z` outside
the four-room comparison. The later Lang2LTL conversion corroborates
the room names and uses a different annotation stage for manipulation.
Exclude the entire normalized instruction with conflicting target
annotations. Deduplicate after NFC, case folding and whitespace
collapse. Preserve original text for prompts.
[Original source paper](https://www.roboticsproceedings.org/rss14/p67.pdf) ·
[Published room mapping](https://github.com/h2r/Lang2LTL/blob/13df1ae71432b92432c4896ded17467e9f6b1f7a/dataset_corlw.py)

Hash the normalized instruction with the domain
`violet-cleanup-transfer-v1` and a zero byte. Select the first six
from each class in SHA-256 order. Classes are single visit, sequential
visit, avoidance and alternative route. Use the remaining deduplicated
eligible instructions to fit the native-only control. Keep the
reference labels of all selected cases within independent grading.

## Arms and endpoint

- **Standalone Luna Low** receives the original instruction, all
  four world predicates, the precise prefix grammar and examples.
- **Luna Low with native markings** receives exactly those fields
  plus the original instruction repeated with every exact color word
  bracketed. The scanner preserves spelling and punctuation.
- **Native retrieval** uses labels from the independent development
  split and never reads the held labels. It retrieves five nearest
  examples by Jaccard similarity of the combined feature set of word
  unigrams, adjacent word bigrams and character trigrams. Vote by the
  sum of neighbor similarities per label. Break a tie by the label
  of the nearest ranked example. Use ascending public case ID for an
  equal neighbor similarity.

Send one call per model arm per case, alternating first arm in each
adjacent pair. Use isolated calls with the same 4,096-byte request
and response limits and 90-second cutoff. The native eligibility gate
accepts exactly one prefix formula over the four room atoms and
`F G ! & |`, or a hold. Score an unavailable response, invalid formula
or hold as zero for coverage. Admitted formulas are correct when
they are equivalent to the reference over all infinite sequences of
four independent Boolean room predicates. Use Spot symmetric
difference emptiness and independently replay any distinguishing
cycle. The evaluator records explicit formula and witness artifacts.
It does not connect to a robot or permit operational effects.

Advance the marked route only when it gains at least four net paired
matches over each control, independently, with one-sided exact
conditional paired `p <= 0.10` against each. Report both directions
of discordance and each instruction class. The sample is a stratified
development transfer screen from one public domain.
