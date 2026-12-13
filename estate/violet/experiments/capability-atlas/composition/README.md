# HRM and EBR on the same Maze-Hard proposals

HRM supplied four successive solution grids per maze. EBR reconstructed all
43,200 candidate tokens exactly and scored the 48 grids without descent. The
lowest-energy selection recovered 5 of 12 published answer grids. HRM's fourth
update reached 9 of 12, the ceiling across the four proposals. Both the
constraint rule and the rule followed by energy ranking made identical
selections. [Frozen protocol](protocol.md) · [Per-case results and input hashes](result.json)

| Selection | Published grid | Structurally valid | Shortest path | Abstained |
| --- | ---: | ---: | ---: | ---: |
| HRM update 4 | 9/12 | 11/12 | 9/12 | 0 |
| EBR minimum energy on HRM proposals | 5/12 | 5/12 | 5/12 | 0 |
| Latest structurally valid HRM proposal | 9/12 | 11/12 | 9/12 | 1 |
| Structurally valid HRM proposal with lowest EBR energy | 9/12 | 11/12 | 9/12 | 1 |
| Standalone breadth-first search | 0/12 | 12/12 | 12/12 | 0 |
| Any of the four HRM proposals | 9/12 | 11/12 | 9/12 | — |

HRM's exact matches at updates 1–4 were 1, 9, 9 and 9 of 12. Grids differed
across updates on 11 cases. Eight cases had both exact and inexact proposals.
Only one case offered two distinct structurally valid grids, and both were
longer than the shortest path. The gated ranker had zero exact wins, zero losses
and 12 ties against both HRM update 4 and the constraint rule.

An independent distance search verified every breadth-first result and every
published target as a shortest path. They were different shortest paths on all
12 mazes. Use the shortest-path column for applications that accept any optimal
route. Use the published-grid column when the output contract specifies that
particular path.

The shared token interface is viable for these checkpoints. The run provides
no incremental ranking benefit from EBR and leaves its ability to discriminate
between structurally valid proposals with different correctness unresolved.
For this grid-routing task, direct breadth-first search achieved the strongest
shortest-path result. This public cohort is small. HRM used four updates of the
released 16-update evaluation schedule, and EBR scored one decoder-consistent
state per proposal with no descent.

## Provenance and measured cost

The CPU worker ran HRM in 134.919 seconds with 585,166,848 bytes of peak memory.
EBR took 5.918 seconds with 294,588,416 bytes of peak memory. The Rust selector,
including all ranking rules and breadth-first search, took 0.001346 seconds with
9,891,840 bytes of peak memory. Times cover each worker command and exclude
waiting for the shared lock. Each model used one PyTorch intra-op and one
inter-op thread. These are single-run measurements on the shared host.

The protocol and adapter were committed at
`a20976480a4fed6f69c35bbadd74506c1fb90904` and the selector and grader at
`e5b9a50bed964a9beb8ffc79301ef176bfdcd84d`. Predictions and selections were
written before the separate grader opened the published answers. The run
archive is `/data/violet/public-models/capability-atlas-01/composition`.
The graded result SHA-256 is
`8de155e4df26143c457ca9c40f9f4279aba6ec9090138a42992652ef9c2c40f8` and the
grading worker receipt SHA-256 is
`72fce8f8a2476388d3dfc8fb8acee858c0257089cc4c82d3227e4f2ee825d0a0`.

- HRM checkpoint SHA-256
  `6a9d5e9e7112ef6e164611dfc9c6a7825a968d766d0a0a8c4b3645f6c0507abe`.
  [Checkpoint](https://huggingface.co/sapientinc/HRM-checkpoint-maze-30x30-hard/blob/0091ad91ff3f32b3562a5ac25a9bd06ad9154b2e/checkpoint) · [Released dataset loader](https://github.com/sapientinc/HRM/blob/ac15626f8db096a63c775b84c9dc868776a6feda/dataset/build_maze_dataset.py)
- EBR checkpoint SHA-256
  `812d1092870f30a7becc169a3526ec43b0c48a532107f69cd3cca2c8feb87cde`.
  The evaluator applied 15 EMA tensors and used checkpoint seed 0.
  [Checkpoint](https://huggingface.co/wxingxu/ebr/blob/da0172a51409281079094bb5f6d19b5bdc1c44bb/maze-hard/maze.pth) · [Released dataset loader](https://github.com/wwillchen/ebr/blob/5036bda850a3db12f0db381935d1a4cbbfda9c30/dataset/build_maze_hard_dataset.py)
- Public Maze-Hard test examples 128–139, zero-based.
  [Pinned split](https://huggingface.co/datasets/sapientinc/maze-30x30-hard-1k/blob/549754de3d67eebe57b6b22c7d226b9412d55b07/test.csv)
