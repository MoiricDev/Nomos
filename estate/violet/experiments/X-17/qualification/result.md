# X-17 · EquiBench lexical controls and trace availability

The three released Python categories yielded 1,200 pairs in 600 correctly matched category groups. Every group contained one positive and one negative companion for the exact same anchor. In variable renaming alone, a source-only token counter ranked the labeled equivalent program closer to the anchor in 197 of 200 groups. Under combined algorithm and variable changes it did so in 112 of 200. The variable-renaming stratum offers little room for an execution-trace model to demonstrate a gain over this lexical control.

| Category | Byte trigram wins / ties / losses | Token wins / ties / losses | Blank negative companions |
| --- | ---: | ---: | ---: |
| Algorithm changes | 111 / 0 / 89 | 116 / 1 / 83 | 1 |
| Variable renaming | 195 / 3 / 2 | 197 / 1 / 2 | 2 |
| Both changes | 104 / 1 / 95 | 112 / 1 / 87 | 2 |

The qualification kept all 600 groups in the main result. Five negative sources contained only ASCII whitespace, including four exact-empty strings. The first run stopped on the nonempty-source assumption and its receipt was retained. The repaired run counted blanks explicitly and reported a nonblank sensitivity check. Strict token wins in that check were 115/199, 195/198, and 110/198. The shortcut in variable renaming survived the exclusion.

The independent audit recovered the same ranks and corpus structure. It found 1,189 distinct source strings, 598 of which recur under multiple category roots, including one source that recurs under different problem IDs. The algorithm and variable-renaming categories share all 200 distinct anchors. A category-only split would therefore leak anchor programs. A future held split needs linked groups for problem identity and exact source overlap across transforms.

The staged files supplied program text, labels and HTML problem descriptions. They provided no direct structured execution-input or trace field in the checked schema. The qualification did not extract or validate any examples embedded in HTML and did not execute submitted programs. The public labels come from contest outcomes and the benchmark's transformations. X-17 still needs independently established behavior on declared probes, held counterexamples, and a matched representation control. [EquiBench paper](https://aclanthology.org/2025.emnlp-main.1718/) · [Pinned release](https://huggingface.co/datasets/anjiangwei/EquiBench-Datasets/tree/620244852a8bf20614265647ab751219dfc35094)

The Rust qualification matched a separate Python check that used exact fractions and regular-expression tokenization. FabricO11y rows `2028` and `2029` retain the failed and passed attempts. The [compact result](result.json) gives the exact data, verifier and result hashes. The public dataset is recoverable from its pinned revision and was staged temporarily. [Frozen method and amendment](README.md)
