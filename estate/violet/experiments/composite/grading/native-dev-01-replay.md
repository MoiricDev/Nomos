# Native development block 1 independent replay

This diagnostic covers only the first 16 development roots (four at each slot width). The independently implemented X-16 evaluator scored all submitted masks over all 81 points, then the result was cross-checked against the original oracle valid-mask sets for all 192 arm-cases. No output was missing, malformed, over its pool cap or past the local deadline. Full-pool arms are diagnostics. No block 2 or confirmation conclusion follows.

| Arm | First correct | Pool covered | Matched unary first | Rescues / losses vs unary |
| --- | ---: | ---: | ---: | ---: |
| grammar-8 | 12/16 | 15/16 | 14/16 | 1 / 3 |
| retrieval-8 | 9/16 | 9/16 | 9/16 | 0 / 0 |
| mix-grammar-retrieval-4x4 | 11/16 | 14/16 | 14/16 | 0 / 3 |

Fixed-order first counts for those pools were 5, 2 and 5. The public-full, fixed-full and unary-full first counts were 12, 2 and 14; all covered 16. Uncertainty is substantial at this sample size; this is a development diagnostic and lacks the pending Luna and model arms.

Public block SHA-256 `2378b805d6d2dfc2ff5d550f73ec338126fc9af712478ae29b284f8e79fb98f5`; frozen candidate stream `795d146e428865105eedc6a684e684fdc5b225d9c107e21b08b53d015691b27b`; scoring policy `713866627a5130f2c9d1a7d8842d8e22a5baeb04e28183e18798bc3306eb0c0d`; normalized results `b2d3998679f4e2503368f31ad1f176e48d67e78c17558a3bd1443d0dc64c456b`; summary `c88491cea3ea899f0785260c0d4c2d74384f2b990c73aef679cc162a6f855dfb`. Locally retained at `/data/violet/composite-v1/custody/native-dev-01/`. The frozen candidate stream is under `/data/violet/composite-v1/proposals/native-dev-01/`; raw cases and oracle stay local. Development oracle SHA-256 `2a9a00e687c67c301430a0bd61cf116ec6aa2be6b45f90d1684de29ddff1ccc8`.
