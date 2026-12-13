# RWKV G1 and stabilized scalar recurrence

## RWKV-7 Goose G1l

Use the official RWKV7-G1l-1.5B-20261031 release,
`5a3308bf1f3523b669c2f6121925019150ea5651`. Use its four exact published
safetensor shards, bundled modeling files and tokenizer with Transformers
5.15.0 in float32 on CPU. Select four distinct official WikiText-2 test
articles using the first row in each eligible article with at least 33
tokens. Use the first 24 tokens as a prefix and the following eight as a
suffix, retain the 33rd as the scoring key, and include the release's
end-of-text token as the initialization token. Match prefix computation in
the reset control. Compare carried prefix state, reset suffix without
prefix, and an unchunked replay. Report exact top-1 and target NLL per arm.
The cache passes the numeric control when all four top tokens match and
maximum logit difference is at most 0.001. Give the paired job four
physical cores and 180 seconds. This budget checks one recent G1 release
under a short-context development workload and supports no scaling claim.

## Official sLSTM scalar cell

Use the published NX-AI xLSTM v2.0.6 vanilla CPU pointwise kernel at
`a5f07ea9f36936bd4c9099fb53260dfe004a3d37`. Use float64 cells without
trainable weights, with eight deterministic sequences of input, forget,
candidate and output gate logits. Every sequence has a final zero gate
vector so it can serve as a black-box reset check. Reconstruct the original
unnormalized scalar recurrence in the grader with direct sigmoid,
exponential, addition and division. Require maximum hidden-output error
of 1e-12 and exact zero from the reset arm on all sequences. This checks
the released stabilized recurrence in its representable scalar regime.
It leaves trained sLSTM language capability and GPU parity open.

Queue all native and grader jobs via the bounded Violet worker. Freeze
model and input hashes before execution and pass only each candidate's
input projection into its offline namespace.

The G1 caller uses the published `state` interface. Its projection requests a single last-position logit vector per row.
