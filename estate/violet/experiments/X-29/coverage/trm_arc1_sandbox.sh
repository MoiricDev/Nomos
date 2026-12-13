#!/usr/bin/env bash
set -euo pipefail

staged=$1
results=$2
here=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
upstream=/data/violet/composite-v1/proposals/upstream
extras=/data/violet/public-models/runtime/cram-extras
sandbox=(/usr/bin/bwrap --unshare-all --unshare-user --disable-userns --die-with-parent
    --clearenv --cap-drop ALL --dev-bind /dev/null /dev/null --dev-bind /dev/urandom /dev/urandom
    --setenv LANG C.UTF-8 --setenv PYTHONPATH /source:/trm-site:/site:/einops
    --setenv PYTHONHASHSEED 0 --setenv OMP_NUM_THREADS 4 --setenv MKL_NUM_THREADS 4
    --setenv OPENBLAS_NUM_THREADS 1 --setenv TMPDIR /tmp --setenv NUMBA_DISABLE_JIT 0
    --size 16777216 --tmpfs /tmp --setenv HOME /tmp
    --ro-bind "$upstream/python/cpython-3.12.16-linux-x86_64-gnu" /python
    --ro-bind "$upstream/venv/lib/python3.12/site-packages" /site
    --ro-bind "$staged/venv/lib/python3.12/site-packages" /trm-site
    --ro-bind "$extras" /einops --ro-bind "$staged/source" /source
    --ro-bind "$staged/v1-native.pt" /weights/checkpoint
    --ro-bind "$staged/v1-config.yaml" /weights/config.yaml
    --ro-bind "$here/trm_arc1_probe.py" /adapter/probe.py
    --ro-bind "$results/fixtures.json" /cases/fixtures.json
    --bind "$results/native" /out)
for lib in ld-linux-x86-64.so.2 libc.so.6 libm.so.6 libdl.so.2 libpthread.so.0 librt.so.1 libutil.so.1 libgcc_s.so.1 libstdc++.so.6 libcrypt.so.2 libz.so.1 libffi.so.8; do
    sandbox+=(--ro-bind "/usr/lib64/$lib" "/lib64/$lib")
done
exec "${sandbox[@]}" --remount-ro / --chdir /tmp -- /python/bin/python3.12 -B /adapter/probe.py predict /cases/fixtures.json /out/predictions.jsonl
