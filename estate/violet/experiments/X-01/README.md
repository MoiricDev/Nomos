# X-01 · CUDA backend parity

The parity pilot fixes one batch, one FP32 matrix multiply, scalar mean-squared error, autodiff with respect to the weight matrix and one SGD update. The [independent fixture](fixture/README.md) was committed before implementation. The plain Rust [CPU reference](reference) independently computes the result and checks agreement with the fixture. The v2 comparer applies the approved per-value limit `abs(actual − reference) <= 1e-5 + 1e-4 * abs(reference)`. It reports max and mean absolute error separately for forward values, loss, gradients and updated weights in each measured trial. It rejects nonfinite or shape-incompatible values, mismatched labels and mixed CUDA toolkit modes.

The two executable candidates have separate Cargo locks. [Burn](burn) uses CUDA and autodiff in Burn 0.22.1 with CubeCL 0.11.4. [Candle](candle) uses CUDA in Candle 0.11.1 with cuBLAS. Both use Rust 1.100.0, cudarc 0.19.10 and explicit CUDA device 0 within the worker's visibility. Boundary tensors and outputs are FP32. Candle explicitly disables reduced-precision FP32 GEMM. Burn delegates its internal implementation to CubeCL. This binary-fraction fixture cannot establish the internal multiply precision of either backend.

## CPU validation and builds

Run from the repository root.

```bash
root=$PWD
"$root/workflow/run-cpu" -- bash -eu -c '
    cd experiments/X-01
    cargo test --manifest-path reference/Cargo.toml --locked --offline
    cargo run --manifest-path reference/Cargo.toml --locked --offline -- reference
'
```

Compile each backend in a separate bounded worker run. Use the same verified toolkit root for the two builds in a comparison, selecting `13.5` for native or `13.4.3` for the fallback.

```bash
root=$PWD
out=$(mktemp -d /data/tmp/violet-x01.XXXXXXXX)
toolkit=/usr/local/cuda-13.5
version=13.5
for arm in burn candle; do
    "$root/workflow/run-cpu" --receipt "$out/$arm-worker.json" -- \
        "$root/experiments/X-01/build-cuda" "$arm" "$version" "$toolkit" "$out/$arm"
done
```

If native 13.5 encounters a toolkit compatibility failure, repeat both builds using `version=13.4.3` and the same independently verified 13.4.3 root, typically `/usr/local/cuda-13.4`. The build checks the real nvcc path and exact release, checks critical library paths, fixes the RTX 3060 target at SM 86, and records compiler output, binary hash, runtime-component hashes and Cargo timings. Cudarc 0.19.10 ships bindings through CUDA 13.4, so both builds explicitly select `CUDARC_CUDA_VERSION=13040` for that API surface. The selected toolkit still supplies native nvcc and libraries. The build command hides CUDA devices and performs compilation and linking only. NVIDIA publishes the exact component versions for both toolkits. [13.5 release notes](https://docs.nvidia.com/cuda/cuda-toolkit-release-notes/) · [13.4.3 release notes](https://docs.nvidia.com/cuda/archive/13.4.3/pdf/CUDA_Toolkit_Release_Notes.pdf)

## Original CPU build evidence

The CPU reference matched the frozen fixture exactly. In the original protocol, three Rust tests passed, including an end-to-end comparison against synthetic candidate receipts. Terra's independent rational checker agreed with the Rust output. [CPU reference and worker receipts](runs/cpu-reference-v1) · [Independent verification](terra/verification.md)

Both locked candidates compiled and linked using the same private CUDA 13.5 root and nvcc 13.5.37. The build records include the reported NVIDIA RPM signatures and payload checks, compiler identity, artifact hashes, and ELF dependencies. Candle generated CUDA kernels during the build. Burn's runtime kernel selection is still unobserved.

| Build | Worker wall time | Peak host memory |
| --- | ---: | ---: |
| Burn/CubeCL | 141.69 s | 3,198,730,240 bytes |
| Candle | 233.52 s | 1,382,277,120 bytes |

Both workers hid CUDA devices, held swap at zero, and had zero memory ceiling or OOM events. These are compile measurements for the recorded build configuration. GPU parity, allocator usage, execution failure rate and step timings remain pending X-00. The 13.4.3 fallback remains conditional. [Native build records](runs/cuda-13.5-build-v1)

## V2 build and verification

The approved tolerance and matched trial schedule compiled and linked with locked, unchanged dependency graphs. Four CPU tests passed, including the tolerance boundary and a corrupted final warmed output that left the cold comparison passing. Terra independently checked the trial schedule, runtime selection and exact CPU arithmetic. [V2 worker receipts and binaries](runs/cuda-13.5-build-v2) · [Independent V2 review](terra/protocol-v2-verification.md)

| V2 build | Worker wall time | Peak host memory |
| --- | ---: | ---: |
| Burn/CubeCL | 142.10 s | 3,406,725,120 bytes |
| Candle | 234.96 s | 2,087,038,976 bytes |

Both builds used the same CUDA 13.5 toolkit with device visibility empty and zero swap, OOM or memory ceiling events. The v2 build receipts supersede v1 for candidate admission. The frozen numeric fixture and historical v1 files remain intact.

## After X-00 qualification

Both CUDA 13.5 backends passed the v2 comparison on 18 November 2026. The maximum absolute difference from the CPU reference was zero across forward values, loss, gradients and SGD weights in one cold and ten warmed steps per backend on this fixture. [Live comparison and worker receipts](runs/fedora-r620-cu135-20261118-v1/comparison.json)

The verified v2 binaries for this workstation are also staged under each backend's local `target/debug` directory. `workflow/qualify-gpu` checks their SHA-256 and CUDA library identities against the committed v2 build records before either candidate starts. A fresh checkout can use the matching binaries from the build directory through `--binary-root`.

Only the GPU worker qualified by [X-00](../X-00/README.md) can run the candidates. The worker must expose a single GPU and set `VIOLET_GPU_UUID` equal to `CUDA_VISIBLE_DEVICES`, `VIOLET_X01_TOOLKIT` to the built label, and `CUDARC_CUDA_VERSION=13040`. Set `CUDA_HOME` to the verified toolkit root and `LD_LIBRARY_PATH` to only its `lib64` directory. Verify the [build record](runs/cuda-13.5-build-v2) component hashes relative to this root and exclude CUDA stubs. The binaries check nvcc and CUDA component versions before initialization. An identical verified toolkit can be installed at a different path from the build. Build scripts do not launch candidate binaries. From inside the qualified workers, run the corresponding `$out/<arm>/target/debug/violet-x01-<arm>` binaries separately and capture stdout to `burn.json` and `candle.json`. Use runtime libraries from the selected toolkit and the actual host driver library. Then run the CPU comparer through the CPU worker.

```bash
"$root/workflow/run-cpu" -- cargo +1.100.0 run --locked --offline \
    --manifest-path "$root/experiments/X-01/reference/Cargo.toml" -- \
    compare "$out/burn.json" "$out/candle.json"
```

The shared v2 protocol reports one cold step, runs three unreported warm-up steps and then reports ten warmed steps. Every step creates fresh device inputs, the initial weights and a fresh autodiff graph. Timings start after upload and synchronization, and end after the forward, backward and SGD work synchronizes. Host readback is outside the interval. Candidate receipts keep the cold timing and output separate from all warmed samples. The comparer requires parity in both phases, and reports them separately. The cold step can pay JIT and autotuning costs. Compare warmed timings after numerical parity and cap compliance are established.

## Backend selection for development

The backend selection workload fits a one-layer transition predictor to the same frozen 32-example minibatch of reversible bounded motion. Both backends use FP32, the same initial weights and 16 SGD updates per trial. A separate scalar CPU implementation checks the final loss and every weight in each run. Timed intervals include forward, backward, update and synchronization. Input upload and outcome readback sit outside them. Each worker reports a cold trial, performs three warmups, and records ten warmed trials.

Compile each arm with `VIOLET_X01_BUILD_PROFILE=backend-selection` in the worker, using the usual locked build and identical SDK. The optional `VIOLET_X01_BUILD_CACHE` may point to the corresponding parity arm's existing target directory. The build copies that cache into the fresh output to preserve the earlier artifacts. Commit the two arms' `binary.sha256` and `toolkit-components.sha256` files under `runs/cuda-13.5-build-selection-v2` before requesting GPU admission.

```bash
./experiments/X-01/run-backend-selection <new-run-id> \
    --build experiments/X-01/runs/cuda-13.5-build-selection-v2 \
    --binaries "$out" --gate "$gate" --toolkit "$toolkit"
```

The runner reverses arm order in the second block. It reports per-arm cold and warmed timing, end-to-end worker duration, peak host RAM and kernel device-memory peak. It selects a backend when its warmed median is lower in both blocks and all four runs meet parity and resource gates. This workload supports a choice for development with small transition batches. Later model comparisons measure their own full training and search workloads.

All four runs passed the independent CPU check. Candle’s warmed medians were 6.03 and 5.72 ms per 16-update trial, versus 30.17 and 29.67 ms for Burn. Candle used up to 311.2 MB of host RAM and 159.4 MB of device memory. Burn used up to 68.6 MB and 121.6 MB respectively. End-to-end worker duration was 2.80–2.85 s for Candle and 2.43–2.64 s for Burn. The selection uses warmed training throughput, so Candle is the development backend for this workload. [Paired GPU comparison and worker receipts](runs/fedora-r620-backend-selection-v2/comparison.json)

The first Burn trial exposed an autodiff lineage failure when marking a weight update trainable for the next step. The rerun detaches the updated weights after each SGD step, then creates a new graph for the next step on the GPU. [First attempt](runs/fedora-r620-backend-selection-v1/block-1/burn/worker.json) · [Frozen rerun build manifests](runs/cuda-13.5-build-selection-v2)
