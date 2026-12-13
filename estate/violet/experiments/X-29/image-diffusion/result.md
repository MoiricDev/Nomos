# One-step denoising on eight Imagenette validation images

This test asks whether the released denoiser uses the corrupted image and whether changing its class label changes reconstruction accuracy. Each checkpoint receives the same eight source images. The input tensor and prediction target differ by checkpoint because their training objectives differ. Lower mean squared error is better within a row.

| Released implementation | Prediction target | Correct label | Rotated label | No class | Simple control |
| --- | --- | ---: | ---: | ---: | ---: |
| DiT-XL/2-256 (Diffusers) | Noise in the VAE latent, scheduler step 500 | 0.037131 | 0.038162 | 0.037940 | 0.997255 |

DiT improved on zero-noise prediction on all eight images. The correct class achieved lower error than the rotated class on six of eight and lower error than the unconditional class on six of eight. The checkpoint performed the large majority of the measured error reduction even without a class label. The released implementation loaded 749,826,464 parameters. The CPU worker used 3.64 GB peak and took 32.43 seconds for loading, 24 forwards and scoring. The median single-image forward took 1.095 seconds. [Per-image errors, weight digest and canonical FabricO11y record](dit-result.json)

The source images belong to a public subset of ImageNet. Training overlap is possible. A controlled noise-reconstruction measurement does not measure full sampled-image fidelity or language reasoning. [Pinned releases, preprocessing and protocol](protocol.md)

The first JiT process stopped during Torch compiler-cache initialization before any model output. The network-isolated namespace has no system password database. The repeat supplied the synthetic local account name `violet-worker` for cache naming. The model source, numerical conditions, targets and input bytes are unchanged.

The second JiT attempt loaded the checkpoint and stopped before a prediction while Torch Inductor invoked the C++ compiler. A namespace smoke test identified two environment dependencies: the compiler needs `PATH=/usr/bin` to locate its internal programs and Fedora links its default linker through `/etc/alternatives/ld`. With both supplied, the same sandbox built and executed a C++ program. The next attempt uses the author-decorated compiled path and limits compile concurrency to one.

The repaired JiT-B/16 compiled run completed on eight Imagenette validation images in 32.84 seconds at a 2.14 GB worker peak, with 131,320,320 model parameters. Mean squared error in its pixel-space clean-image target was 0.01560344 with the correct class, 0.01568997 with a rotated class, 0.01564389 with a null class and 0.32441302 for the simple control. The correct class reduced error on seven of eight images against each class control and all eight against the simple control. This establishes a small class-conditioning effect on one fixed noise level in this development panel. DiT’s latent noise target uses different units, so the two mean errors cannot rank the models. The completed compiled run closed the eager fallback without launching it. [JiT result, per-image errors and signed receipt](jit-result.json)
