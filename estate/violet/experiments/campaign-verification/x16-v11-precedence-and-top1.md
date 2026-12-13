# X-16 v1.1 public precedence and top-1 replay

The independent Rust interpreter recomputed public-example mismatch counts for all 3,760 assignments on 128 development cases, matching artifact SHA-256 `7e43efc3f02381396f84f76b588aece4cb8ac9bca0b8b891686a3309558e814a`. Across all ten ranker configurations, 1,280 rankings were accepted within the decision deadline, were complete permutations of their common pools, and obeyed public-example precedence where required. Fit, model, prediction, timing and input identity hashes matched their frozen artifacts.

The independent replay checked all 1,280 top-1 real-check classifications against the separately evaluated valid-assignment sets. All agreed. The selected ridge penalty was 0.01 for unary, pairwise and nonlinear models. These checks do not evaluate the ordered timed search endpoint or select a cost decision; those require separate replay after the timed runs complete.
