# Independent held-out score verification

The frozen held-out score was independently recomputed in memory from the private campaign's manifest, sealed answer key, configurations and prediction archive, using the archived validation timing. The recomputed serialized score was byte-for-byte identical to `score.json`. No models were rerun and the sealed answer key remained local.

- The score worker recorded source revision `4b244a44235454b755fb24d6c3d04fb071303fa9`; the scorer source used for this replay matched that revision.
- The private and archived manifests both had SHA-256 `d54ff8b69223808f77432be1ee656e2722be73a7dbeec7e5d343a8bbe1540843`.
- Archived and recomputed score SHA-256: `5dfd8bfaaacca95c316b6a65685d56640349e903f12d5a2b7ad3e61df732dd57`.
- Archived validation timing SHA-256: `1e816505a8f4eb92bfd1f3b52e69907ec07af9fc232cc4cbb98ba502220531f0`.

The archive contains five seeds and all five held-out conditions. The scorer verified configuration, sealed-key, prediction and validation-timing bindings. All arms reported the selected CUDA device, and the candidate arms had no safety regression under the recorded invalid-output measure.

Latent planning versus the frozen tabular control had a mean paired accuracy difference of −0.13052, with a paired 95% interval of [−0.14840, −0.11265]. The neural forward-training MAC difference was 0.5257%. Masked editing versus the frozen grammar control had a mean paired accuracy difference of −0.12434. Its equal-deadline difference was negative in every seed, with mean −0.13344. Neither candidate met its frozen promotion criterion.

Planning covered 697 queries: 505 had two observations and one action in the prefix, and 192 had three observations and two actions. These results do not establish broad long-context memory performance. The 1 ms editing deadline covers one proposal plus independently measured behavioral validation; late proposals count as failures. It does not equalize training cost or measure a multi-proposal throughput budget. These conclusions are limited to the frozen workload and archived measurements.
