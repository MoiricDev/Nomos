# X-15 independent development audit

Read-only audit of generator revision `05ade6dc5e9e6a582c12195194dc3b437a81dfe9`, binary SHA-256 `5af719e9880898bda73b531fa6ca82a649de72b710af71bfd4c6faa8b90c6638`. The source plan and public projection hashes are reported by `projection_check.py`; the worker receipt records the paths and resource result. The first attempt stopped because the independent adapter did not recognize the valid `train` stratum. The corrected second attempt passed.

The audit checked all 1,024 training and 256 development queries: shortest distances and Boolean labels, public projection identities and training labels, relabeling, simple edges, two-edge switches, per-vertex degrees, reciprocal dyads, and rooted isomorphism with the supplied canonical graph. Distinct degree signatures ruled out every cross-split rooted isomorphism. Development has 64 matched, 32 depth and 32 topology roots. Both simple source-to-target paths cover the two serial fork/join modules and their arms on each topology root. Neither module lies on a shortest path in any of the 32 topology roots, a descriptive limitation of this shift.

This is an audit of the specified development projection, not a fit, a score, a confirmation release, or evidence of model performance. Construction distribution, other generation properties and full candidate lifecycle checks need their own evidence.
