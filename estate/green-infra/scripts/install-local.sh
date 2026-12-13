#!/usr/bin/env sh
set -eu

SKIP_BUILD=0
for arg in "$@"; do
  case "$arg" in
    --skip-build) SKIP_BUILD=1 ;;
    -h|--help)
      echo "Usage: $0 [--skip-build]"
      exit 0
      ;;
    *)
      echo "error: unknown argument: $arg" >&2
      exit 1
      ;;
  esac
done

ROOT_DIR="$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)"
cd "$ROOT_DIR"

TARGET_DIR="${CARGO_TARGET_DIR:-/data/cargo-target}"

if [ "$SKIP_BUILD" -eq 0 ]; then
  ./scripts/build-wasm-head.sh
  cargo build --release --target-dir "$TARGET_DIR" \
    -p infra-ui --bin infra-ui \
    -p node-ctrl --bin node-ctrl \
    -p node-vcs --bin node-vcs \
    -p green-infra --bin green-infra --bin metron-jail
fi

RAW_DEPLOY_DIR="${GREEN_INFRA_DEPLOY_DIR:-$HOME/.local/opt/green-infra}"
mkdir -p "$RAW_DEPLOY_DIR"
DEPLOY_DIR="$(CDPATH= cd -- "$RAW_DEPLOY_DIR" && pwd)"

mkdir -p \
  "$DEPLOY_DIR/bin" \
  "$DEPLOY_DIR/share" \
  "$DEPLOY_DIR/docs/notes" \
  "$HOME/.local/bin" \
  "$HOME/.local/share/applications" \
  "$HOME/.config/systemd/user" \
  "$HOME/.local/state/green-infra"

for bin in infra-ui node-ctrl node-vcs green-infra metron-jail; do
  src="$TARGET_DIR/release/$bin"
  if [ ! -f "$src" ]; then
    echo "error: missing release binary $src (re-run without --skip-build)" >&2
    exit 1
  fi
  install -m 0755 "$src" "$DEPLOY_DIR/bin/$bin.new"
  mv -f "$DEPLOY_DIR/bin/$bin.new" "$DEPLOY_DIR/bin/$bin"
  ln -sfn "$DEPLOY_DIR/bin/$bin" "$HOME/.local/bin/$bin"
done

if [ -f "docs/PLAN.md" ]; then
  install -m 0644 "docs/PLAN.md" "$DEPLOY_DIR/docs/PLAN.md.new"
  mv -f "$DEPLOY_DIR/docs/PLAN.md.new" "$DEPLOY_DIR/docs/PLAN.md"
fi
for note in docs/notes/*.md; do
  [ -f "$note" ] || continue
  base="$(basename "$note")"
  install -m 0644 "$note" "$DEPLOY_DIR/docs/notes/$base.new"
  mv -f "$DEPLOY_DIR/docs/notes/$base.new" "$DEPLOY_DIR/docs/notes/$base"
done

cat > "$DEPLOY_DIR/share/green-infra.svg.new" <<'EOF'
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64" width="64" height="64">
  <rect x="2" y="2" width="60" height="60" rx="14" fill="#f6f2ea" stroke="#14592f" stroke-width="3"/>
  <path d="M18 39 L32 47 L46 39 L46 24 L32 16 L18 24 Z" fill="#ede7dc" stroke="#14592f" stroke-width="2.5" stroke-linejoin="round"/>
  <path d="M18 24 L32 32 L46 24 M32 32 L32 47" fill="none" stroke="#14592f" stroke-width="2.2" stroke-linejoin="round"/>
  <circle cx="32" cy="16" r="3.5" fill="#14592f"/>
  <circle cx="18" cy="39" r="3.5" fill="#1d5c8a"/>
  <circle cx="46" cy="39" r="3.5" fill="#14592f"/>
  <circle cx="32" cy="32" r="3.2" fill="#14592f"/>
</svg>
EOF
chmod 0644 "$DEPLOY_DIR/share/green-infra.svg.new"
mv -f "$DEPLOY_DIR/share/green-infra.svg.new" "$DEPLOY_DIR/share/green-infra.svg"

cat > "$DEPLOY_DIR/bin/launch-cockpit.sh.new" <<EOF
#!/usr/bin/env sh
set -eu
cd "$DEPLOY_DIR"
exec "$DEPLOY_DIR/bin/infra-ui" "\$@"
EOF
chmod 0755 "$DEPLOY_DIR/bin/launch-cockpit.sh.new"
mv -f "$DEPLOY_DIR/bin/launch-cockpit.sh.new" "$DEPLOY_DIR/bin/launch-cockpit.sh"

cat > "$DEPLOY_DIR/bin/launch-wasm-web.sh.new" <<'EOF'
#!/usr/bin/env sh
set -eu
systemctl --user start green-infra-ctrl.service
i=0
while [ "$i" -lt 60 ]; do
  if curl -sf -g http://[::1]:8080/health >/dev/null 2>&1; then
    break
  fi
  i=$((i + 1))
  sleep 0.05
done
exec xdg-open "http://[::1]:8080/"
EOF
chmod 0755 "$DEPLOY_DIR/bin/launch-wasm-web.sh.new"
mv -f "$DEPLOY_DIR/bin/launch-wasm-web.sh.new" "$DEPLOY_DIR/bin/launch-wasm-web.sh"

JJ_REV="unknown"
if command -v jj >/dev/null 2>&1; then
  JJ_REV="$(jj log --no-graph -r @ -T 'change_id.short(8) ++ " " ++ commit_id.short(8)' 2>/dev/null || echo "unknown")"
fi
INSTALLED_UTC="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
{
  printf "installed_utc=%s\n" "$INSTALLED_UTC"
  printf "jj_rev=%s\n" "$JJ_REV"
  printf "deploy_dir=%s\n" "$DEPLOY_DIR"
  sha256sum \
    "$DEPLOY_DIR/bin/infra-ui" \
    "$DEPLOY_DIR/bin/node-ctrl" \
    "$DEPLOY_DIR/bin/node-vcs" \
    "$DEPLOY_DIR/bin/green-infra" \
    "$DEPLOY_DIR/bin/metron-jail" \
    "crates/node-ctrl/assets/pkg/cockpit_leptos_bg.wasm"
} > "$DEPLOY_DIR/VERSION.new"
chmod 0644 "$DEPLOY_DIR/VERSION.new"
mv -f "$DEPLOY_DIR/VERSION.new" "$DEPLOY_DIR/VERSION"

UNIT_PATH="$HOME/.config/systemd/user/green-infra-ctrl.service"
cat > "$UNIT_PATH.new" <<EOF
[Unit]
Description=green-infra Control Plane (Jacquard Leptos Cockpit + quinn-proto QUIC)
After=network.target

[Service]
Type=simple
WorkingDirectory=$DEPLOY_DIR
ExecStart=$DEPLOY_DIR/bin/node-ctrl --bind [::1]:8080 --quic-bind [::1]:8443 --db %h/.local/state/green-infra/leases.sqlite
Restart=on-failure
RestartSec=2
MemoryHigh=192M
MemoryMax=256M
CPUQuota=100%
TasksMax=64
NoNewPrivileges=true

[Install]
WantedBy=default.target
EOF
chmod 0644 "$UNIT_PATH.new"
mv -f "$UNIT_PATH.new" "$UNIT_PATH"

if command -v systemctl >/dev/null 2>&1; then
  systemctl --user daemon-reload
  if systemctl --user is-active --quiet green-infra-ctrl.service; then
    systemctl --user restart green-infra-ctrl.service
  fi
fi

DESKTOP_PATH="$HOME/.local/share/applications/green-infra-cockpit.desktop"
cat > "$DESKTOP_PATH.new" <<EOF
[Desktop Entry]
Type=Application
Name=Green Infra Cockpit
Comment=Pure-IPv6 infrastructure cockpit (native Iced + Jacquard Leptos WASM)
Exec=$DEPLOY_DIR/bin/launch-cockpit.sh
Icon=$DEPLOY_DIR/share/green-infra.svg
Terminal=false
Categories=Development;System;Monitor;
StartupWMClass=green-infra-cockpit
StartupNotify=true
Actions=fabric;wasm-web;moiric-cockpit;wasm-stop;

[Desktop Action fabric]
Name=Open Live FabricO11y View
Exec=$DEPLOY_DIR/bin/launch-cockpit.sh --fabric

[Desktop Action wasm-web]
Name=Open WASM Web Cockpit (Browser)
Exec=$DEPLOY_DIR/bin/launch-wasm-web.sh

[Desktop Action moiric-cockpit]
Name=Open GCP moiric Cockpit
Exec=xdg-open http://[fd10:100::1]:8080/

[Desktop Action wasm-stop]
Name=Stop WASM Web Head Service
Exec=systemctl --user stop green-infra-ctrl.service
EOF
chmod 0644 "$DESKTOP_PATH.new"
mv -f "$DESKTOP_PATH.new" "$DESKTOP_PATH"

if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database "$HOME/.local/share/applications" >/dev/null 2>&1 || true
fi

if command -v gsettings >/dev/null 2>&1; then
  CURRENT_FAVS="$(gsettings get org.gnome.shell favorite-apps 2>/dev/null || true)"
  case "$CURRENT_FAVS" in
    *"green-infra-cockpit.desktop"*)
      ;;
    "@as []"|"[]")
      gsettings set org.gnome.shell favorite-apps "['green-infra-cockpit.desktop']" || true
      ;;
    \[*\])
      PREFIX="${CURRENT_FAVS%]}"
      gsettings set org.gnome.shell favorite-apps "$PREFIX, 'green-infra-cockpit.desktop']" || true
      ;;
  esac
fi

echo "Installed green-infra to $DEPLOY_DIR ($JJ_REV)"
