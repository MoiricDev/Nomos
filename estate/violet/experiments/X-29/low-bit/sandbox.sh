#!/usr/bin/bash
set -euo pipefail
arm=$1
out=$2
root=/data/violet/x29-runs/low-bit/input
runtime=/data/violet/composite-v1/proposals/upstream/python/cpython-3.12-linux-x86_64-gnu
packages=/data/violet/public-models/capability-atlas-01/editflow/venv/lib/python3.12/site-packages
source_dir=$(cd -- "$(dirname -- "$0")" && pwd)
mkdir -m 700 -- "$out"
cases="$root/cases.json"
entry=(/inference.py "$arm")
case "$arm" in
    i2s)
        model=(--ro-bind "$root/bitnet-i2s-retry.gguf" /inputs/model.gguf
               --ro-bind "$root/bitnet-packed" /inputs/tokenizer
               --ro-bind "$root/../bitnet-build/bin" /bin-native)
        ;;
    packed) model=(--ro-bind "$root/bitnet-packed" /inputs/model) ;;
    bf16-master) model=(--ro-bind "$root/bitnet-bf16" /inputs/model) ;;
    littlebit2|littlebit2-likelihood)
        model=(--ro-bind "$root/littlebit2" /inputs/model
               --ro-bind "$root/samsung-src/quantization" /vendor/quantization)
        if [[ "$arm" == littlebit2-likelihood ]]; then
            model+=(--ro-bind "$source_dir/infer.py" /infer.py
                    --ro-bind "$source_dir/likelihood.py" /likelihood.py
                    --ro-bind "$source_dir/../bolmo/score.py" /score.py)
            cases=/data/violet/x29-runs/bolmo/input/cases.json
            entry=(/likelihood.py)
        fi
        ;;
    *) exit 2 ;;
esac
exec /usr/bin/timeout --kill-after=3 210 /usr/bin/bwrap \
    --unshare-all --unshare-user --disable-userns --new-session --die-with-parent \
    --clearenv --cap-drop ALL --ro-bind /usr/lib64 /lib64 --dev /dev --proc /proc \
    --size 67108864 --tmpfs /tmp --setenv HOME /tmp --setenv LANG C.UTF-8 \
    --setenv HF_HUB_OFFLINE 1 --setenv TRANSFORMERS_OFFLINE 1 --setenv TOKENIZERS_PARALLELISM false \
    --setenv CUDA_VISIBLE_DEVICES "" --setenv OMP_NUM_THREADS 3 --setenv MKL_NUM_THREADS 3 \
    --setenv TORCHDYNAMO_DISABLE 1 --setenv PYTHONUNBUFFERED 1 \
    --setenv PYTHONPATH /vendor:/runtime/packages:/runtime/extras \
    --ro-bind "$runtime" /runtime/python --ro-bind "$packages" /runtime/packages \
    --ro-bind "$root/python-extras" /runtime/extras \
    --ro-bind "$cases" /inputs/cases.json --ro-bind "$source_dir/infer.py" /inference.py \
    "${model[@]}" --bind "$out" /outputs --remount-ro / --chdir /tmp -- \
    /runtime/python/bin/python3.12 -B -s "${entry[@]}"
