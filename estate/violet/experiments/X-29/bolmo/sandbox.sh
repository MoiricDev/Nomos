#!/usr/bin/bash
set -euo pipefail
arm=$1
out=$2
root=/data/violet/x29-runs/bolmo/input
runtime=/data/violet/composite-v1/proposals/upstream/python/cpython-3.12-linux-x86_64-gnu
packages=/data/violet/public-models/capability-atlas-01/editflow/venv/lib/python3.12/site-packages
source_dir=$(cd -- "$(dirname -- "$0")" && pwd)
case "$arm" in
    bolmo) tokenizer=(--ro-bind "$root/hf-cache/hub" /reference-hf/hub) ;;
    olmo2) tokenizer=() ;;
    *) exit 2 ;;
esac
mkdir -m 700 -- "$out"
exec /usr/bin/timeout --kill-after=3 180 /usr/bin/bwrap \
    --unshare-all --unshare-user --disable-userns --new-session --die-with-parent \
    --clearenv --cap-drop ALL --ro-bind /usr/lib64 /lib64 --dev /dev --proc /proc \
    --size 67108864 --tmpfs /tmp --setenv HOME /tmp --setenv LANG C.UTF-8 \
    --setenv HF_HUB_CACHE /reference-hf/hub --setenv HF_MODULES_CACHE /tmp/hf/modules \
    --setenv HF_HUB_OFFLINE 1 --setenv TRANSFORMERS_OFFLINE 1 --setenv TOKENIZERS_PARALLELISM false \
    --setenv CUDA_VISIBLE_DEVICES "" --setenv OMP_NUM_THREADS 4 --setenv MKL_NUM_THREADS 4 \
    --setenv TORCHDYNAMO_DISABLE 1 --setenv PYTHONUNBUFFERED 1 \
    --setenv PYTHONPATH /runtime/packages:/runtime/extras \
    --ro-bind "$runtime" /runtime/python --ro-bind "$packages" /runtime/packages \
    --ro-bind "$root/extras" /runtime/extras "${tokenizer[@]}" \
    --ro-bind "$root/cases.json" /inputs/cases.json --ro-bind "$root/$arm" /inputs/model \
    --ro-bind "$source_dir/score.py" /score.py \
    --bind "$out" /outputs --remount-ro / --chdir /tmp -- \
    /runtime/python/bin/python3.12 -B -s /score.py "$arm"
