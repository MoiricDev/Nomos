#!/usr/bin/env bash
# Run one frozen stage of the Violet weight-space experiment on the shared CPU queue.
set -euo pipefail

archive=/data/violet/public-models/wsp-rust-01
registry=/data/violet/public-models
baseline="$registry/baselines/qwen-coder-instruct/ea3f2471cf1b1f0db85067f1ef93848e38e88c25"
variants="$registry/variants/qwen-coder-instruct"
venv=/data/violet/composite-v1/proposals/upstream/venv
train="$registry/rust-tune-01/fixtures/train.jsonl"
source_dir=experiments/public-models/wsp-rust
engine="$archive/weight-space"
protocol_sha=850318cc5da012cba30a7b3348ad7cb045bc313114cb42392aa2629eb8a39e49
baseline_sha=f9523886352217ded3aeeef552b381af79d568c6d49a4b9e423288cea56b0a44
runner=(python3 -B "$source_dir/run.py")
stage=${1:?Specify capture, fit, patch, calibration, heldout or reuse}

git diff --quiet HEAD -- "$source_dir" experiments/public-models/rust-tune experiments/local-benchmarks
run_worker() {
    local receipt=$1
    shift
    workflow/run-cpu --receipt "$archive/$receipt.worker.json" -- "$@"
}

check_hash() {
    local expected=$1 file=$2
    local measured
    measured=$(sha256sum -- "$file")
    [[ ${measured%% *} == "$expected" ]]
}

case "$stage" in
capture)
    run_worker capture "${runner[@]}" capture --checkpoint "$baseline" --venv "$venv" \
        --records "$train" --output "$archive/capture"
    ;;
fit)
    protocol=${2:?Specify the frozen PI protocol file}
    check_hash "$protocol_sha" "$protocol"
    run_worker build rustc +1.100.0 --edition 2024 -O -C target-cpu=native \
        "$source_dir/weight_space.rs" -o "$engine"
    run_worker test-build rustc +1.100.0 --edition 2024 --test -O \
        "$source_dir/weight_space.rs" -o "$archive/weight-space-tests"
    run_worker test "$archive/weight-space-tests"
    run_worker fit "${runner[@]}" fit --records "$train" --capture "$archive/capture" \
        --engine "$engine" --protocol "$protocol" --protocol-sha256 "$protocol_sha" --output "$archive/fit"
    ;;
patch)
    check_hash "$(jq -er .fit_sha256 "$archive/fit/receipt.json")" "$archive/fit/fit.json"
    check_hash "$(jq -er .engine_sha256 "$archive/fit/receipt.json")" "$engine"
    for arm in target sham; do
        manifest="$archive/fit/$arm.bin"
        check_hash "$(jq -er ".${arm}_column_manifest_sha256" "$archive/fit/receipt.json")" "$manifest"
        run_worker "fork-$arm" python3 -B experiments/public-models/registry.py \
            --root "$registry" fork qwen-coder-instruct "wsp-rust-$arm-01"
        (set -o noclobber
         run_worker "patch-$arm" "$engine" patch "$baseline/model.safetensors" \
            "$variants/wsp-rust-$arm-01" "$manifest" > "$archive/patch-$arm.json")
        chmod a-w "$archive/patch-$arm.json"
    done
    ;;
calibration|heldout|reuse)
    case "$stage" in
    calibration)
        records="$archive/fit/calibration.jsonl"
        records_sha=$(jq -er .calibration_unlabeled_sha256 "$archive/fit/receipt.json")
        ;;
    heldout|reuse)
        test -s "$archive/calibration-replay.json"
        records=${2:?Specify the frozen candidate input file}
        records_sha=${3:?Specify its frozen SHA-256}
        if [[ $stage == reuse ]]; then
            [[ $records_sha == 646fa0c2dd3c18cda02c41f6c9c941876e0a7ada76196204e1e934ebe7df22f8 ]]
        fi
        ;;
    esac
    check_hash "$records_sha" "$records"
    for arm in baseline target sham; do
        checkpoint=$baseline
        weights_sha=$baseline_sha
        if [[ $arm != baseline ]]; then
            checkpoint="$variants/wsp-rust-$arm-01"
            weights_sha=$(jq -er .sha256 "$archive/patch-$arm.json")
        fi
        run_worker "$stage-$arm" "${runner[@]}" predict --checkpoint "$checkpoint" \
            --weights-sha256 "$weights_sha" --venv "$venv" --records "$records" \
            --records-sha256 "$records_sha" --output "$archive/$stage-$arm"
    done
    if [[ $stage == calibration ]]; then
        run_worker calibration-replay "${runner[@]}" replay --fit "$archive/fit" \
            --baseline "$archive/calibration-baseline" --target "$archive/calibration-target" \
            --sham "$archive/calibration-sham" --target-patch "$archive/patch-target.json" \
            --sham-patch "$archive/patch-sham.json" --output "$archive/calibration-replay.json"
    fi
    ;;
*) printf 'Unknown stage %s\n' "$stage" >&2; exit 1 ;;
esac
