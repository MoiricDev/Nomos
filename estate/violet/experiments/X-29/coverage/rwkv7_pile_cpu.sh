#!/usr/bin/env bash
set -euo pipefail
umask 077

assets=$1
result=$2
here=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
upstream=/data/violet/composite-v1/proposals/upstream
python="$upstream/venv/bin/python"

(cd "$assets" && sha256sum --check --status inputs.sha256)
PYTHONPATH="$assets/dynamics:/data/violet/x29-runs/dynamics/assets/torchvision" \
    "$python" -B "$here/rwkv7_pile.py" prepare "$assets" "$result"

sandbox=(/usr/bin/bwrap --unshare-all --unshare-user --disable-userns --new-session
    --die-with-parent --clearenv --cap-drop ALL --dev /dev --proc /proc
    --size 16777216 --tmpfs /tmp --ro-bind /usr/lib64 /usr/lib64 --symlink usr/lib64 /lib64
    --ro-bind "$upstream/python/cpython-3.12.16-linux-x86_64-gnu" /python
    --ro-bind "$upstream/venv/lib/python3.12/site-packages" /site
    --ro-bind "$assets/dynamics/native.py" /adapter/native.py
    --ro-bind "$assets/runtime.whl" /weights/runtime.whl
    --ro-bind "$assets/rwkv" /source/rwkv
    --ro-bind "$assets/checkpoint.pth" /weights/checkpoint.pth
    --ro-bind "$result/pile-input.json" /input.json
    --setenv PYTHONPATH /site:/source --setenv LANG C --setenv HOME /tmp --setenv TMPDIR /tmp
    --setenv OMP_NUM_THREADS 4 --setenv MKL_NUM_THREADS 4 --setenv OPENBLAS_NUM_THREADS 1)
"${sandbox[@]}" --remount-ro / --chdir /tmp -- /python/bin/python3.12 -B /adapter/native.py rwkv7 \
    > "$result/predictions.json" 2> "$result/native-stderr.txt"
chmod 0400 "$result/predictions.json"
"$python" -B "$here/rwkv7_pile.py" score "$result" "$result/result.json"
