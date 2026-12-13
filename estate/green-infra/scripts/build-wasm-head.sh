#!/usr/bin/env sh
set -eu

ROOT_DIR="$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)"
cd "$ROOT_DIR"

TARGET_DIR="${CARGO_TARGET_DIR:-/data/cargo-target}"
MAX_WASM_BYTES=256000

# Select active toolchain if wasm32-unknown-unknown sysroot is present, else use local `stable`.
SYSROOT="$(rustc --print sysroot 2>/dev/null || true)"
if [ ! -d "$SYSROOT/lib/rustlib/wasm32-unknown-unknown" ]; then
  if rustup run stable rustc --print sysroot >/dev/null 2>&1; then
    STABLE_SYS="$(rustup run stable rustc --print sysroot)"
    if [ -d "$STABLE_SYS/lib/rustlib/wasm32-unknown-unknown" ]; then
      export RUSTUP_TOOLCHAIN="stable"
    else
      echo "error: wasm32-unknown-unknown rustlib not found in active or stable toolchain" >&2
      exit 1
    fi
  else
    echo "error: wasm32-unknown-unknown rustlib not found" >&2
    exit 1
  fi
fi

# Resolve upstream Jacquard `cockpit-leptos` manifest (honoring `.cargo/config.toml` [patch]).
COCKPIT_MANIFEST="$(cargo metadata --format-version 1 2>/dev/null \
  | jq -r '.packages[] | select(.name == "cockpit-leptos") | .manifest_path' \
  | head -n 1)"
if [ -z "$COCKPIT_MANIFEST" ] || [ ! -f "$COCKPIT_MANIFEST" ]; then
  echo "error: could not locate upstream cockpit-leptos manifest via cargo metadata" >&2
  exit 1
fi

# Build upstream Jacquard Leptos 0.8 (`cockpit-leptos`) Islands `hydrate` WASM bundle (`/pkg/cockpit_leptos*`).
CARGO_PROFILE_RELEASE_OPT_LEVEL=z \
CARGO_PROFILE_RELEASE_LTO=true \
CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1 \
CARGO_PROFILE_RELEASE_PANIC=abort \
cargo build --manifest-path "$COCKPIT_MANIFEST" \
  --no-default-features --features hydrate \
  --target wasm32-unknown-unknown --release \
  --target-dir "$TARGET_DIR"

OUT_LEPTOS="$TARGET_DIR/wasm32-unknown-unknown/release/cockpit_leptos.wasm"
PKG_DIR="crates/node-ctrl/assets/pkg"
mkdir -p "$PKG_DIR"

run_bindgen_and_opt() {
  wasm-bindgen --target web --no-typescript --out-dir "$PKG_DIR" "$OUT_LEPTOS"
  wasm-opt -Oz --all-features -o "$PKG_DIR/cockpit_leptos_bg.wasm.opt" "$PKG_DIR/cockpit_leptos_bg.wasm"
  mv -f "$PKG_DIR/cockpit_leptos_bg.wasm.opt" "$PKG_DIR/cockpit_leptos_bg.wasm"
}

if command -v wasm-bindgen >/dev/null 2>&1 && command -v wasm-opt >/dev/null 2>&1; then
  run_bindgen_and_opt
elif command -v nix >/dev/null 2>&1; then
  nix shell nixpkgs#wasm-bindgen-cli nixpkgs#binaryen --command sh -eu -c '
    wasm-bindgen --target web --no-typescript --out-dir "$1" "$2"
    wasm-opt -Oz --all-features -o "$1/cockpit_leptos_bg.wasm.opt" "$1/cockpit_leptos_bg.wasm"
    mv -f "$1/cockpit_leptos_bg.wasm.opt" "$1/cockpit_leptos_bg.wasm"
  ' -- "$PKG_DIR" "$OUT_LEPTOS"
else
  echo "error: neither wasm-bindgen+wasm-opt nor nix found in PATH" >&2
  exit 1
fi

LEPTOS_WASM="$PKG_DIR/cockpit_leptos_bg.wasm"
LEPTOS_MAGIC="$(od -An -tx1 -N4 "$LEPTOS_WASM" | tr -d ' \n')"
if [ "$LEPTOS_MAGIC" != "0061736d" ]; then
  echo "error: invalid leptos wasm magic ($LEPTOS_MAGIC)" >&2
  exit 1
fi
LEPTOS_BYTES="$(wc -c < "$LEPTOS_WASM" | tr -d ' ')"
echo "Built $LEPTOS_WASM from $COCKPIT_MANIFEST (hydrate islands): $LEPTOS_BYTES bytes (magic=0061736d)"
if [ "$LEPTOS_BYTES" -gt "$MAX_WASM_BYTES" ]; then
  echo "error: hydrate WASM bundle $LEPTOS_BYTES bytes exceeds ${MAX_WASM_BYTES}B budget" >&2
  exit 1
fi
