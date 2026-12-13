# X-00 readback verification

GPT-6.1 Terra independently reviewed the two receipts from the 18 November 2026 read-only preflight. The worker ran on revision `76c35f49a2341786f2ae81251d6e0ca5f24b9b45` under policy `fedora-shared-v1`. The input executable was `experiments/X-00/preflight.py`. The worker receipt includes the exact command and the policy and launcher hashes.

| Artifact | SHA-256 |
| --- | --- |
| [GPU readback](limit.json) | `80012d7d4e76ac859627f1f219ff6f094af43ad931b04210bba520deebce7186` |
| [Service receipt](worker.json) | `50976ef45ba567acf6b39e5ef57843c44104400bd41d96cc5effa73d1f4e7b66` |

The service reported `memory.max = 3999997952`, zero swap, an unlimited CPU bandwidth setting in every visible non-root ancestor, nice 10, scheduler weights 10, empty CUDA visibility and a 40,062,976-byte cgroup memory peak. Its memory events recorded zero OOMs.

The RTX 3060 Laptop GPU reported 6,144 MiB and driver 615.78.08. The namespace query exited zero and returned `Unable to get memory limit: Not Supported`. The service had neither `dmem.max` nor `misc.max`, and the trial made zero CUDA allocation requests. The read-only probe succeeded. Worker-level GPU allocation enforcement remains unqualified. Terra's verification consisted of artifact inspection. The service did not exercise interactive responsiveness or another limiter.
