# Cross-background shuffled-question control

The 87 original native cases retain the original background, evidence and opaque identity. The [permutation](shuffle_questions.py) matches each case to another case whose background and question both differ. It uses only the approved public projection, with deterministic hash ordering, and gives each original question to a distinct target case.

Both the causal and association-only arms rejected every shuffled question during parsing. The resulting endpoint is zero of 87 for each arm under the same invalid-output rule. The two arms share the parser. The control measures whether that parser uses linkage between the question and evidence.

| Artifact | Identity |
| --- | --- |
| Source revision | `6f3dfabf5aeb6491f3d2adee488e10486367b839` |
| Shuffled public projection | `5709ef67f505098ab2737d07e9cc249b91138e357ae535234ea34405ca1a99f1` |
| Frozen predictions | `a548d41e94b0b9bd461474a6bf32487477a04fb4974d84cc52fc74d95cdbff16` |
| Signed canonical entry | `1514` |
