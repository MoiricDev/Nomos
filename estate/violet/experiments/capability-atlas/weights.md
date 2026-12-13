# Released weight files

Each row gives the files assigned to one model and task in the atlas. Bytes measure the downloaded checkpoint containers. Stored elements count entries in the released tensors, including buffers and repeated storage that a model loader can tie together. Neither column gives peak inference RAM. Three NCM releases each need both their generator and their separately stored tokenizer weights.

| Released specialist | Files | Stored tensor entries | Checkpoint bytes |
|---|---:|---:|---:|
| ncm-xsum | 2 | 163,436,177 | 653,981,290 |
| ncm-tinystories | 2 | 144,428,812 | 578,022,486 |
| ncm-sudoku-easy | 2 | 40,574,539 | 162,376,412 |
| lewm-pusht | 1 | 18,042,672 | 72,290,721 |
| cram/graph-coloring | 1 | 7,396 | 30,794 |
| cram/maze-unique | 1 | 18 | 1,877 |
| cram/sudoku-extreme | 1 | 526,338 | 2,107,529 |
| ebr/graph-coloring | 1 | 14,172,180 | 56,703,704 |
| ebr/maze-hard | 1 | 3,547,156 | 14,202,622 |
| ebr/sudoku-extreme | 1 | 3,552,276 | 14,225,006 |
| trm/attention-ppbench | 1 | 7,270,914 | 29,089,098 |
| trm/mlp-sudoku-extreme | 1 | 5,030,402 | 20,126,965 |
| hrm-maze | 1 | 27,271,682 | 109,103,458 |
| opendcoder | 1 | 630,167,424 | 1,260,367,448 |
| qwen-coder-instruct | 1 | 494,032,768 | 988,097,824 |
| coconut-prontoqa | 1 | 201,641,472 | 806,633,890 |
| codi-gpt2 | 1 | 183,098,880 | 406,398,137 |
| gpt2 | 1 | 137,022,720 | 548,105,171 |
| mamba-130m | 1 | 129,135,360 | 516,567,560 |
| **Frozen cohort total** | **22** | **2,202,959,186** | **6,238,431,992** |

The supplementary Text8 Edit Flow archive occupies 2,887,183,269 bytes and contains multiple kinds of training state. Its selected inference weights contain 180,408,323 parameters across 122 tensors. The observed whole worker peaked at 2,937,053,184 bytes on the native Text8 study. [Supplementary checkpoint and memory measurement](editflow/README.md)

Violet ran local model workers sequentially under one shared lock to keep model costs attributable and fit its 16 GB, zero-swap budget. CPU batches held several examples or alternatives in one loaded model. In the maze composition, HRM wrote 48 proposals and released its memory before EBR loaded and scored those same proposals. The pure coordinator can combine specialists without holding every weight file in memory at once. The hosted Luna sessions ran separately. [Resource limits](../../research/workstation.md) · [Maze handoff and measured costs](composition/README.md) · [Cross-release coordinate checks](backbones/README.md)
