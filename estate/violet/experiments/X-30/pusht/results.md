# PushT visual rollout and rendered observations

The frozen LeWM checkpoint completed all 80 development views and all 160 held views. The SVG route failed its preregistered improvement gate. Exact four-branch simulator search met the alternative gate with true initial state and a local simulator.

## Held results

There were 32 independent starts with five views each. Each view ranked the same bank of four fixed, legal 40-action alternatives for its physical start. Higher terminal T-block intersection over union (IoU) means the block finished closer to the externally prescribed pose. The median gap between the best and worst available branches was 0.188. Every start had at least two contact branches that moved the block more than five world pixels.

| View | LeWM mean IoU | Matched pixel geometry mean IoU | LeWM minus pixel geometry, paired 95% interval |
|---|---:|---:|---:|
| Native | 0.25726 | 0.32083 | −0.06357 [−0.10711, −0.02335] |
| SVG | 0.26203 | 0.32083 | −0.05880 [−0.10302, −0.01875] |
| SVG with different palette and draw order | 0.23697 | 0.32083 | −0.08386 [−0.12669, −0.04291] |
| Reflected native | 0.26149 | 0.32056 | −0.05907 [−0.10343, −0.01901] |
| Reflected SVG | 0.26412 | 0.32056 | −0.05644 [−0.10144, −0.01571] |

Exact simulator search reached 0.33597 mean IoU. Its p95 was 76.3 ms for four cold branch runs, including resets, reconstruction of the common prefix and rendering history. It had access to true initial state and the simulator. The matched pixel heuristic used the delivered view, known palette and action bank. Its native p95 was 39.4 ms. The native model had a warm p95 of 155.1 ms, with a 227 ms checkpoint load measured separately. The SVG model had a warm p95 of 151.4 ms, with a separately measured 76.1 ms p95 for SVG generation from already extracted silhouettes and rasterization. The p95 values cover different stages. The worker used four physical cores on an Intel i7-10750H. The offline held inference worker took 24.62 seconds for 160 cases and peaked at 401,297,408 bytes.

Base SVG LeWM chose retreat on all 32 held starts and matched the mean initial overlap of 0.26203. The native model chose retreat on 30 of 32. Exact search chose retreat on 17 of 32. A palette and draw-order change preserved the measured silhouettes at 1.000 IoU and changed 8 of the 32 SVG model choices. The matched pixel heuristic changed zero choices. Reflected case choice agreement was 30/32 for SVG and 29/32 for native LeWM.

Retain this checkpoint and adapter for controlled visual dynamics research. When true state and the pinned simulator are available in this workload, the measurements favor exact search. For the pixel-only workload, the matched geometry heuristic earned greater terminal overlap in each tested view. These results cover a controlled PushT v1 protocol with one fixed candidate bank, a block-only goal image, one frozen checkpoint, and one open-loop four-second action horizon. Two separate qualification starts reproduced cold states and input pixels exactly. An independent auditor reconstructed the promised goal shapes and recomputed all 256 original and mirrored held terminal IoUs from archived polygons. The independent arithmetic check used the stage's recorded physics outcomes.

## Reproduction identifiers

The evaluated implementation uses Git commit `3b70dda41c4a09c9a048ff45daff84f280d7f70a`. The launcher captured empty working-copy child `80c15a081e77c95ad0c3f2be84d615f3126cd3de` with the same Git tree `45c4e1f67f998705b76c4e80c26ebd7a7d7b6b47`. Before opening the held oracle for grading, the worker froze all predicted distances.

| Evidence | SHA-256 |
|---|---|
| Held candidate inputs and exact action banks | `935cb9e1a5fab578dc0abfbd89faa3229ba5ad273313a9d1a51920ac20fe5cb1` |
| Held physics and pixel/geometry controls | `6557ffad0f455cd65d86e20df3b534ccaaf8a7ef86b8201b941bbddac30bb4cf` |
| Held rendered source and stage timings | `16cd9d3297bdc218afc9f3f5d9d23cc9c807c8b58f12d12ccf3655b95519fa0f` |
| Held sealed prediction stream | `7b79ce6552a31fe0ac287bd5462a11fca91d43937bdc9b136dab07c1aef12aec` |
| Held aggregate | `19dc8d003b0e5091234171be258d0027f8d12081196fc4f5ffa834d01e513394` |
| Development aggregate | `cf61180754331bc823f90a0fa00501a8e355beb4f795ccf2e2c60bca691ba3fa` |
