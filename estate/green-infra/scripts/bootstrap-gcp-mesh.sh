#!/usr/bin/env sh
# Idempotent, zero-public-SSH WireGuard wg0 + FabricO11y canonical mesh bootstrap
# for GCP project `moiric` (us-central1-a). Pure POSIX sh, zero Python.
# ZERO-TRUST INVARIANTS:
#   - Zero WG private keys in GCE metadata (each VM generates its own key on-node;
#     node-ctrl publishes ONLY its public key via GCE guest-attributes).
#   - Zero SSH private keys copied to node-ctrl (ProxyCommand from laptop only).
#   - All JSON configs rendered locally with jq (no remote jq dependency).
# HOST SAFETY: Never stops, disables, or touches local host fabric-server services.
set -eu

MODE="dry-run"
PROJECT="${GREEN_INFRA_GCP_PROJECT:-moiric}"
ZONE="${GREEN_INFRA_GCP_ZONE:-us-central1-a}"
STATE_DIR="${GREEN_INFRA_STATE_DIR:-$HOME/.local/state/green-infra}"
CTRL_EXT_IPV6="${GREEN_INFRA_CTRL_EXT_IPV6:-2600:1900:4000:1b54:0:1:0:0}"
OBS_ULA="${GREEN_INFRA_OBS_ULA:-fd20:5fa:d190:0:0:3:0:0}"
VCS_ULA="${GREEN_INFRA_VCS_ULA:-fd20:5fa:d190:0:0:2:0:0}"
WG_MTU=1360
WG_PORT=51820
FABRIC_PORT=17440
NM_CONN="green-infra-wg0"
TSS2_PKGS="tpm-udev libtss2-mu0 libtss2-rc0 libtss2-sys1 libtss2-tcti-cmd0 libtss2-tcti-device0 libtss2-tcti-mssim0 libtss2-tcti-swtpm0 libtss2-esys-3.0.2-0"
SCRUB_VMS=""

usage() {
  cat <<'EOF'
Usage: scripts/bootstrap-gcp-mesh.sh [--dry-run | --apply] [options]

Options:
  --dry-run            Validate plan and print redaction-safe steps (default; zero mutations)
  --apply              Execute idempotent WireGuard wg0 + FabricO11y + node services bootstrap
  --project <id>       GCP project ID (default: moiric)
  --zone <zone>        GCP zone (default: us-central1-a)
  --state-dir <path>   Local key/token state dir (default: ~/.local/state/green-infra)
  -h, --help           Show this help
EOF
}

while [ "$#" -gt 0 ]; do
  case "$1" in
    --dry-run) MODE="dry-run" ;;
    --apply) MODE="apply" ;;
    --project)
      shift
      [ "$#" -gt 0 ] || { echo "error: --project requires a value" >&2; exit 1; }
      PROJECT="$1"
      ;;
    --zone)
      shift
      [ "$#" -gt 0 ] || { echo "error: --zone requires a value" >&2; exit 1; }
      ZONE="$1"
      ;;
    --state-dir)
      shift
      [ "$#" -gt 0 ] || { echo "error: --state-dir requires a value" >&2; exit 1; }
      STATE_DIR="$1"
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "error: unknown argument: $1" >&2
      usage >&2
      exit 1
      ;;
  esac
  shift
done

ROOT_DIR="$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)"
WG_DIR="$STATE_DIR/wg0"
FAB_DIR="$STATE_DIR/fabrico11y"
SSH_DIR="$STATE_DIR/ssh"
SSH_KEY="$SSH_DIR/mesh_ed25519"
SSH_PUB="$SSH_DIR/mesh_ed25519.pub"
SSH_KNOWN="$SSH_DIR/known_hosts"
SSH_KNOWN_JUMP="$SSH_DIR/known_hosts_jump"
SSH_KNOWN_PEERS="$SSH_DIR/known_hosts_peers"

umask 077
TMP_STAGE="$(mktemp -d "${TMPDIR:-/tmp}/green-infra-mesh.XXXXXX")"
chmod 0700 "$TMP_STAGE"

cleanup_trap() {
  rc="$?"
  if [ "$MODE" = "apply" ] && [ -n "$SCRUB_VMS" ]; then
    for vm in $SCRUB_VMS; do
      gcloud compute instances remove-metadata "$vm" \
        --project="$PROJECT" --zone="$ZONE" --keys=startup-script >/dev/null 2>&1 || true
    done
  fi
  rm -rf "$TMP_STAGE"
  exit "$rc"
}
trap cleanup_trap EXIT INT TERM

log() { printf '[%s] %s\n' "$MODE" "$*"; }
die() { printf 'error: %s\n' "$*" >&2; exit 1; }
require_cmd() { command -v "$1" >/dev/null 2>&1 || die "required command missing: $1"; }

run_wg() {
  if command -v wg >/dev/null 2>&1; then
    wg "$@"
  elif command -v nix >/dev/null 2>&1; then
    nix shell nixpkgs#wireguard-tools --command wg "$@"
  else
    die "neither 'wg' nor 'nix' is available on PATH"
  fi
}

run_patchelf() {
  if command -v patchelf >/dev/null 2>&1; then
    patchelf "$@"
    return $?
  fi
  for cand in /nix/store/*-patchelf-*/bin/patchelf; do
    if [ -x "$cand" ]; then
      "$cand" "$@"
      return $?
    fi
  done
  if command -v nix >/dev/null 2>&1; then
    nix shell nixpkgs#patchelf --command patchelf "$@"
    return $?
  fi
  die "neither 'patchelf' nor 'nix' is available to bundle glibc runtime for Debian 12 targets"
}

gen_hex_token() { od -An -tx1 -N 32 /dev/urandom | tr -d ' \n'; }

resolve_bin() {
  name="$1"
  for cand in \
    "$HOME/.local/opt/green-infra/bin/$name" \
    "$ROOT_DIR/target/release/$name" \
    "$HOME/.local/bin/$name"; do
    if [ -x "$cand" ]; then
      printf '%s\n' "$cand"
      return 0
    fi
  done
  command -v "$name" 2>/dev/null || return 1
}

ssh_mesh() {
  host="$1"
  shift
  ssh -i "$SSH_KEY" \
    -o BatchMode=yes \
    -o ConnectTimeout=8 \
    -o StrictHostKeyChecking=accept-new \
    -o UserKnownHostsFile="$SSH_KNOWN" \
    "root@$host" "$@"
}

# ProxyCommand tunnel through node-ctrl (fd10:100::1) — mesh SSH private key NEVER leaves laptop.
# Jump host known_hosts (SSH_KNOWN_JUMP) and internal ULA peer known_hosts (SSH_KNOWN_PEERS) stay isolated.
ssh_via_ctrl() {
  target="$1"
  shift
  ssh -i "$SSH_KEY" \
    -o BatchMode=yes \
    -o ConnectTimeout=8 \
    -o StrictHostKeyChecking=accept-new \
    -o UserKnownHostsFile="$SSH_KNOWN_PEERS" \
    -o ProxyCommand="ssh -i '$SSH_KEY' -o BatchMode=yes -o ConnectTimeout=8 -o StrictHostKeyChecking=accept-new -o UserKnownHostsFile='$SSH_KNOWN_JUMP' -W [%h]:%p root@fd10:100::1" \
    "root@$target" "$@"
}

scp_mesh() {
  src="$1"
  host="$2"
  dst="$3"
  scp -q -i "$SSH_KEY" \
    -o BatchMode=yes \
    -o ConnectTimeout=8 \
    -o StrictHostKeyChecking=accept-new \
    -o UserKnownHostsFile="$SSH_KNOWN" \
    "$src" "root@[$host]:$dst"
}

mark_for_scrub() {
  case " $SCRUB_VMS " in
    *" $1 "*) ;;
    *) SCRUB_VMS="$SCRUB_VMS $1" ;;
  esac
}

scrub_startup_metadata() {
  vm="$1"
  case " $SCRUB_VMS " in
    *" $vm "*)
      gcloud compute instances remove-metadata "$vm" \
        --project="$PROJECT" --zone="$ZONE" --keys=startup-script >/dev/null
      new_list=""
      for item in $SCRUB_VMS; do
        [ "$item" = "$vm" ] || new_list="$new_list $item"
      done
      SCRUB_VMS="$new_list"
      ;;
  esac
}

check_prereqs() {
  log "Checking local prerequisites (zero-Python toolchain + firewall checks)..."
  require_cmd jq
  require_cmd curl
  require_cmd ssh
  require_cmd scp
  require_cmd ssh-keygen
  require_cmd nmcli
  require_cmd gcloud
  require_cmd tar
  if command -v wg >/dev/null 2>&1; then
    log "  wg: $(command -v wg)"
  elif command -v nix >/dev/null 2>&1; then
    log "  wg: will invoke via 'nix shell nixpkgs#wireguard-tools --command wg'"
  else
    die "wireguard-tools ('wg') or 'nix' required"
  fi
  for bin in node-ctrl node-vcs fabric fabric-server spindle fabric-query fabric-adapter; do
    if p="$(resolve_bin "$bin")"; then
      log "  bin[$bin]: $p"
    else
      if [ "$MODE" = "apply" ]; then
        die "missing required x86_64 binary: $bin"
      else
        log "  bin[$bin]: MISSING (must be built/installed before --apply)"
      fi
    fi
  done

  if [ "$MODE" = "dry-run" ]; then
    log "  [plan] verify VPC firewall rules on green-infra-vpc (udp/$WG_PORT -> node-ctrl; intra-zone green-infra-mesh)"
  else
    fw_json="$(gcloud compute firewall-rules list --project="$PROJECT" --filter="network~green-infra-vpc" --format=json)"
    printf '%s' "$fw_json" | jq -e 'any(.[]; (.allowed // []) | any(.[]; .IPProtocol == "udp" and ((.ports // []) | index("51820"))))' >/dev/null \
      || die "missing udp/51820 ingress firewall rule on green-infra-vpc"
    printf '%s' "$fw_json" | jq -e 'any(.[]; ((.sourceTags // []) | index("green-infra-mesh")) and ((.targetTags // []) | index("green-infra-mesh")))' >/dev/null \
      || die "missing intra-zone green-infra-mesh firewall rule on green-infra-vpc"
    log "  VPC firewall rules verified (udp/$WG_PORT -> node-ctrl, intra-zone green-infra-mesh)"
  fi
}

# Step (a): Generate/load local 0600 cockpit WG key, mesh SSH key, and disjoint FabricO11y tokens.
# Note: VM WG private keys (ctrl/obs/vcs) are generated ON-NODE and never touch GCE metadata or local disk.
ensure_credentials() {
  log "Step (a): Local cockpit WG key ($WG_DIR), mesh SSH key ($SSH_DIR) & disjoint FabricO11y tokens ($FAB_DIR)"
  if [ "$MODE" = "dry-run" ]; then
    if [ -f "$WG_DIR/cockpit.pub" ]; then
      log "  [reuse] $WG_DIR/cockpit.key (0600) pub=$(cat "$WG_DIR/cockpit.pub")"
    else
      log "  [create] $WG_DIR/cockpit.key (0600) + $WG_DIR/cockpit.pub"
    fi
    log "  [on-node] ctrl/obs/vcs WG private keys generated exclusively on each VM (zero private keys in metadata)"
    for tok in reader node-observability node-ctrl node-vcs; do
      if [ -f "$FAB_DIR/$tok.token" ]; then
        log "  [reuse] $FAB_DIR/$tok.token (0600, contents redacted)"
      else
        log "  [create] $FAB_DIR/$tok.token (0600, 32B random hex, disjoint)"
      fi
    done
    COCKPIT_PUB="DRY_RUN_COCKPIT_PUB"
    CTRL_PUB="DRY_RUN_CTRL_PUB"
    OBS_PUB="DRY_RUN_OBS_PUB"
    VCS_PUB="DRY_RUN_VCS_PUB"
    return 0
  fi

  mkdir -p "$WG_DIR" "$FAB_DIR" "$SSH_DIR"
  chmod 0700 "$STATE_DIR" "$WG_DIR" "$FAB_DIR" "$SSH_DIR"

  k="$WG_DIR/cockpit.key"
  p="$WG_DIR/cockpit.pub"
  if [ ! -s "$k" ]; then
    run_wg genkey > "$k"
    chmod 0600 "$k"
    log "  generated $k (0600)"
  else
    chmod 0600 "$k"
  fi
  if [ ! -s "$p" ]; then
    run_wg pubkey < "$k" > "$p"
    chmod 0644 "$p"
  fi
  COCKPIT_PUB="$(tr -d '\r\n' < "$p")"

  if [ ! -s "$SSH_KEY" ]; then
    ssh-keygen -q -t ed25519 -N "" -C "green-infra-wg0-mesh" -f "$SSH_KEY"
    chmod 0600 "$SSH_KEY"
    chmod 0644 "$SSH_PUB"
    log "  generated mesh SSH key $SSH_KEY (0600, laptop-only)"
  fi
  touch "$SSH_KNOWN" "$SSH_KNOWN_JUMP" "$SSH_KNOWN_PEERS"
  chmod 0600 "$SSH_KNOWN" "$SSH_KNOWN_JUMP" "$SSH_KNOWN_PEERS"

  # Disjoint grants enforced by fabric-server (fabric-server/src/lib.rs:151).
  for tok in reader node-observability node-ctrl node-vcs; do
    f="$FAB_DIR/$tok.token"
    if [ ! -s "$f" ]; then
      gen_hex_token > "$f"
      chmod 0600 "$f"
      log "  generated disjoint token $f (0600, contents redacted)"
    else
      chmod 0600 "$f"
    fi
  done

  CTRL_PUB=""
  OBS_PUB=""
  VCS_PUB=""
  [ -s "$WG_DIR/ctrl.pub" ] && CTRL_PUB="$(tr -d '\r\n' < "$WG_DIR/ctrl.pub")"
  [ -s "$WG_DIR/obs.pub" ] && OBS_PUB="$(tr -d '\r\n' < "$WG_DIR/obs.pub")"
  [ -s "$WG_DIR/vcs.pub" ] && VCS_PUB="$(tr -d '\r\n' < "$WG_DIR/vcs.pub")"
  log "  loaded cockpit pubkey ($COCKPIT_PUB)"
}

# Step (b): Zero-secret GCE startup-script for node-ctrl (generates WG private key on-node, publishes ONLY pubkey).
write_ctrl_startup_script() {
  out="$1"
  mesh_pub_line="$2"
  cat > "$out" <<EOF
#!/usr/bin/env sh
set -eu
export DEBIAN_FRONTEND=noninteractive
umask 077

if ! command -v wg >/dev/null 2>&1; then
  apt-get update -qq
  apt-get install -y -qq wireguard-tools openssh-server curl
else
  ls /var/lib/apt/lists/*Packages* >/dev/null 2>&1 || apt-get update -qq
fi

# Cache wireguard-tools + Debian 12 libtss2 .debs for offline internal VMs (all JSON configs are rendered locally with jq).
mkdir -p /var/cache/green-infra-stage/debs/partial /var/cache/green-infra-stage/bin
cd /var/cache/green-infra-stage/debs
apt-get download wireguard-tools $TSS2_PKGS
ls /var/cache/green-infra-stage/debs/wireguard-tools_*.deb >/dev/null
ls /var/cache/green-infra-stage/debs/libtss2-esys-3.0.2-0_*.deb >/dev/null
DEBIAN_FRONTEND=noninteractive dpkg -i /var/cache/green-infra-stage/debs/tpm-udev_*.deb /var/cache/green-infra-stage/debs/libtss2-*.deb >/dev/null
ldconfig
[ -f /var/lib/systemd/credential.secret ] || systemd-creds setup >/dev/null 2>&1 || true

mkdir -p /root/.ssh
chmod 0700 /root/.ssh
PUB_LINE='$mesh_pub_line'
touch /root/.ssh/authorized_keys
chmod 0600 /root/.ssh/authorized_keys
grep -Fqx "\$PUB_LINE" /root/.ssh/authorized_keys || printf '%s\n' "\$PUB_LINE" >> /root/.ssh/authorized_keys

mkdir -p /etc/wireguard
chmod 0700 /etc/wireguard
if [ ! -s /etc/wireguard/wg0.key ]; then
  wg genkey > /etc/wireguard/wg0.key
  chmod 0600 /etc/wireguard/wg0.key
fi
wg pubkey < /etc/wireguard/wg0.key > /etc/wireguard/wg0.pub
chmod 0644 /etc/wireguard/wg0.pub

CTRL_KEY="\$(tr -d '\r\n' < /etc/wireguard/wg0.key)"
cat > /etc/wireguard/wg0.conf <<WGCONF
[Interface]
Address = fd10:100::1/64
ListenPort = $WG_PORT
MTU = $WG_MTU
PrivateKey = \$CTRL_KEY

[Peer]
# laptop cockpit
PublicKey = $COCKPIT_PUB
AllowedIPs = fd10:100::20/128
WGCONF
chmod 0600 /etc/wireguard/wg0.conf
unset CTRL_KEY

# Preserve GCE IPv6 default route (RA) while enabling IPv6 forwarding across wg0 hub (C2).
PRIMARY_IF="\$(ip -6 route show default | awk '{for(i=1;i<=NF;i++) if(\$i=="dev"){print \$(i+1); exit}}')"
[ -n "\$PRIMARY_IF" ] || PRIMARY_IF="ens4"
cat > /etc/sysctl.d/99-green-infra-wg0.conf <<SYSCTL
net.ipv6.conf.all.forwarding=1
net.ipv6.conf.default.forwarding=1
net.ipv6.conf.all.accept_ra=2
net.ipv6.conf.default.accept_ra=2
net.ipv6.conf.\${PRIMARY_IF}.accept_ra=2
SYSCTL
sysctl --system >/dev/null
if systemctl is-active --quiet systemd-networkd; then
  mkdir -p /etc/systemd/network/99-gce-accept-ra.network.d
  cat > /etc/systemd/network/99-gce-accept-ra.network.d/accept-ra.conf <<'NETD'
[Network]
IPv6AcceptRA=yes
NETD
fi

systemctl enable --now wg-quick@wg0.service

mkdir -p /etc/ssh/sshd_config.d /etc/systemd/system/ssh.service.d
cat > /etc/ssh/sshd_config.d/99-green-infra-wg0.conf <<'SSHD'
ListenAddress fd10:100::1
PermitRootLogin prohibit-password
PasswordAuthentication no
KbdInteractiveAuthentication no
SSHD
cat > /etc/systemd/system/ssh.service.d/wg0.conf <<'UNIT'
[Unit]
After=wg-quick@wg0.service
Wants=wg-quick@wg0.service
UNIT
systemctl disable --now ssh.socket >/dev/null 2>&1 || true
systemctl daemon-reload
systemctl enable --now ssh.service
systemctl restart ssh.service

# Publish ONLY the public key to GCE guest attributes AFTER wg0 & sshd are live (true readiness gate).
curl -sf -X PUT -H "Metadata-Flavor: Google" --data-binary @/etc/wireguard/wg0.pub \
  "http://metadata.google.internal/computeMetadata/v1/instance/guest-attributes/green-infra/wg-pub"
EOF
  chmod 0600 "$out"
  sh -n "$out"
}

reconcile_ctrl_wg0() {
  # Reconciles node-ctrl wg0.conf peers (::20, plus ::2/::4 once known) and accept_ra=2 on every run (H3, C2).
  # Explicitly preserves on-node /etc/wireguard/wg0.key and verifies pubkey identity before & after wg syncconf.
  ssh_mesh fd10:100::1 "sh -s" <<EOF
set -eu
umask 077
[ -s /etc/wireguard/wg0.key ] || { echo "missing on-node /etc/wireguard/wg0.key" >&2; exit 1; }
EXPECTED_PUB="\$(wg pubkey < /etc/wireguard/wg0.key)"
CTRL_KEY="\$(tr -d '\r\n' < /etc/wireguard/wg0.key)"
PRIMARY_IF="\$(ip -6 route show default | awk '{for(i=1;i<=NF;i++) if(\$i=="dev"){print \$(i+1); exit}}')"
[ -n "\$PRIMARY_IF" ] || PRIMARY_IF="ens4"
cat > /etc/sysctl.d/99-green-infra-wg0.conf <<SYSCTL
net.ipv6.conf.all.forwarding=1
net.ipv6.conf.default.forwarding=1
net.ipv6.conf.all.accept_ra=2
net.ipv6.conf.default.accept_ra=2
net.ipv6.conf.\${PRIMARY_IF}.accept_ra=2
SYSCTL
sysctl --system >/dev/null

cat > /etc/wireguard/wg0.conf.new <<WGCONF
[Interface]
Address = fd10:100::1/64
ListenPort = $WG_PORT
MTU = $WG_MTU
PrivateKey = \$CTRL_KEY

[Peer]
# laptop cockpit
PublicKey = $COCKPIT_PUB
AllowedIPs = fd10:100::20/128
WGCONF
unset CTRL_KEY
if [ -n "$VCS_PUB" ]; then
  cat >> /etc/wireguard/wg0.conf.new <<WGVCS

[Peer]
# node-vcs
PublicKey = $VCS_PUB
AllowedIPs = fd10:100::2/128
WGVCS
fi
if [ -n "$OBS_PUB" ]; then
  cat >> /etc/wireguard/wg0.conf.new <<WGOBS

[Peer]
# node-observability
PublicKey = $OBS_PUB
AllowedIPs = fd10:100::4/128
WGOBS
fi
chmod 0600 /etc/wireguard/wg0.conf.new
mv -f /etc/wireguard/wg0.conf.new /etc/wireguard/wg0.conf
wg-quick strip wg0 > /run/wg0-strip.conf
chmod 0600 /run/wg0-strip.conf
wg syncconf wg0 /run/wg0-strip.conf
rm -f /run/wg0-strip.conf
LIVE_PUB="\$(wg show wg0 public-key)"
[ "\$LIVE_PUB" = "\$EXPECTED_PUB" ] || { echo "wg0 pubkey drift after syncconf" >&2; exit 1; }
EOF
}

bootstrap_node_ctrl() {
  log "Step (b): Bootstrap node-ctrl (on-node WG keygen, guest-attributes pubkey, accept_ra=2, sshd on fd10:100::1:22)"
  if [ "$MODE" = "dry-run" ]; then
    log "  [plan] set metadata enable-guest-attributes=TRUE + zero-secret startup-script (contains NO private keys; trap scrubs on every exit)"
    log "  [plan] on node-ctrl: wg genkey on-node -> publish ONLY wg0.pub via guest-attributes; set accept_ra=2 + forwarding=1; bind sshd to fd10:100::1:22"
    log "  [plan] laptop reads ctrl pubkey via 'gcloud compute instances get-guest-attributes node-ctrl --query-path=green-infra/wg-pub'"
    log "  [plan] reconcile node-ctrl wg0.conf + accept_ra=2 via wg syncconf on every run (idempotent)"
    return 0
  fi

  if ssh_mesh fd10:100::1 "wg show wg0 >/dev/null 2>&1"; then
    CTRL_PUB="$(ssh_mesh fd10:100::1 "tr -d '\r\n' < /etc/wireguard/wg0.pub")"
    printf '%s\n' "$CTRL_PUB" > "$WG_DIR/ctrl.pub"
    chmod 0644 "$WG_DIR/ctrl.pub"
    log "  node-ctrl already reachable over wg0 (pub=$CTRL_PUB); reconciling wg0.conf + accept_ra=2"
    reconcile_ctrl_wg0
    return 0
  fi

  mesh_pub="$(tr -d '\r\n' < "$SSH_PUB")"
  ctrl_script="$TMP_STAGE/ctrl-startup.sh"
  write_ctrl_startup_script "$ctrl_script" "$mesh_pub"

  mark_for_scrub node-ctrl
  gcloud compute instances add-metadata node-ctrl \
    --project="$PROJECT" --zone="$ZONE" \
    --metadata="enable-guest-attributes=TRUE" \
    --metadata-from-file="startup-script=$ctrl_script"
  gcloud compute instances reset node-ctrl --project="$PROJECT" --zone="$ZONE"

  log "  waiting for node-ctrl to publish wg0 public key via GCE guest-attributes..."
  i=0
  CTRL_PUB=""
  while [ "$i" -lt 45 ]; do
    CTRL_PUB="$(gcloud compute instances get-guest-attributes node-ctrl \
      --project="$PROJECT" --zone="$ZONE" \
      --query-path="green-infra/wg-pub" \
      --format=json 2>/dev/null | jq -r '(if type == "array" then .[0].value else .queryValue.items[0].value end) // empty' | tr -d '\r\n' || true)"
    if [ -n "$CTRL_PUB" ]; then
      break
    fi
    i=$((i + 1))
    sleep 4
  done
  [ -n "$CTRL_PUB" ] || die "timed out reading node-ctrl wg-pub from GCE guest-attributes"
  printf '%s\n' "$CTRL_PUB" > "$WG_DIR/ctrl.pub"
  chmod 0644 "$WG_DIR/ctrl.pub"
  log "  fetched node-ctrl wg0 public key ($CTRL_PUB)"
}

# Step (c): Configure local Fedora laptop wg0 via nmcli (green-infra-wg0).
configure_local_wg0() {
  log "Step (c): Local Fedora laptop wg0 via nmcli ($NM_CONN: fd10:100::20/64 -> [$CTRL_EXT_IPV6]:$WG_PORT MTU $WG_MTU)"
  if [ "$MODE" = "dry-run" ]; then
    log "  [plan] import 0600 wg0 config via nmcli as '$NM_CONN' (iface wg0, MTU $WG_MTU, ipv4.method disabled, ipv6.never-default yes)"
    log "  [host-safety] local host fabric-server / olo-fabric-server / /data/violet services untouched"
    return 0
  fi

  if nmcli -t -f NAME,STATE connection show --active | grep -Fxq "$NM_CONN:activated" \
    && ssh_mesh fd10:100::1 "hostname" >/dev/null 2>&1; then
    log "  reusing active local NetworkManager connection '$NM_CONN' (node-ctrl reachable)"
    return 0
  fi

  cockpit_key="$(tr -d '\r\n' < "$WG_DIR/cockpit.key")"
  wg_conf="$TMP_STAGE/$NM_CONN.conf"
  cat > "$wg_conf" <<EOF
[Interface]
Address = fd10:100::20/64
MTU = $WG_MTU
PrivateKey = $cockpit_key

[Peer]
PublicKey = $CTRL_PUB
Endpoint = [$CTRL_EXT_IPV6]:$WG_PORT
AllowedIPs = fd10:100::/64
PersistentKeepalive = 25
EOF
  chmod 0600 "$wg_conf"
  unset cockpit_key

  if nmcli -t -f NAME connection show | grep -Fxq "$NM_CONN"; then
    nmcli connection delete "$NM_CONN" >/dev/null
  fi
  nmcli connection import type wireguard file "$wg_conf" >/dev/null
  nmcli connection modify "$NM_CONN" \
    connection.interface-name wg0 \
    wireguard.mtu "$WG_MTU" \
    ipv4.method disabled \
    ipv6.method manual \
    ipv6.addresses "fd10:100::20/64" \
    ipv6.never-default yes
  nmcli connection up "$NM_CONN" >/dev/null
  rm -f "$wg_conf"
  log "  local NetworkManager connection '$NM_CONN' is UP"
}

wait_for_ctrl_wg0() {
  [ "$MODE" = "apply" ] || return 0
  log "Waiting for wg0 SSH reachability on node-ctrl (fd10:100::1:22)..."
  i=0
  while [ "$i" -lt 45 ]; do
    if ssh_mesh fd10:100::1 "hostname" >/dev/null 2>&1; then
      scrub_startup_metadata node-ctrl
      log "  node-ctrl reachable over wg0; startup-script metadata scrubbed"
      return 0
    fi
    i=$((i + 1))
    sleep 4
  done
  die "timed out waiting for node-ctrl over wg0 (check IPv6 egress to [$CTRL_EXT_IPV6]:$WG_PORT)"
}

# Step (d): Stage stripped x86_64 binaries + cached .debs; relay via laptop ProxyCommand (no SSH key on ctrl).
write_internal_peer_startup() {
  out="$1"
  ula="$2"
  mesh_pub_line="$3"
  cat > "$out" <<EOF
#!/usr/bin/env sh
set -eu
umask 077
mkdir -p /root/.ssh /etc/ssh/sshd_config.d
chmod 0700 /root/.ssh
PUB_LINE='$mesh_pub_line'
touch /root/.ssh/authorized_keys
chmod 0600 /root/.ssh/authorized_keys
grep -Fqx "\$PUB_LINE" /root/.ssh/authorized_keys || printf '%s\n' "\$PUB_LINE" >> /root/.ssh/authorized_keys
cat > /etc/ssh/sshd_config.d/99-green-infra-internal.conf <<'SSHD'
ListenAddress $ula
PermitRootLogin prohibit-password
PasswordAuthentication no
KbdInteractiveAuthentication no
SSHD
systemctl disable --now ssh.socket >/dev/null 2>&1 || true
systemctl enable --now ssh.service
systemctl restart ssh.service
EOF
  chmod 0600 "$out"
}

deploy_runtime_and_bins() {
  mode="$1"   # direct | proxy
  target="$2"
  shift 2
  # Remaining args are binary names in $TMP_STAGE/bins
  manifest_sha="$({
    (cd "$TMP_STAGE/lib" && sha256sum ld-linux-x86-64.so.2 libc.so.6 libm.so.6 libgcc_s.so.1 libresolv.so.2)
    (cd "$TMP_STAGE/bins" && sha256sum "$@")
  } | sha256sum | awk '{print $1}')"

  if [ "$mode" = "direct" ]; then
    remote_sha="$(ssh_mesh "$target" "cat /opt/green-infra/.manifest.sha256 2>/dev/null || true" | tr -d '\r\n')"
    if [ "$remote_sha" = "$manifest_sha" ]; then
      ssh_mesh "$target" "chmod 0755 /opt/green-infra /opt/green-infra/lib /usr/local/bin && chown root:root /opt/green-infra /opt/green-infra/lib /usr/local/bin"
      log "  runtime + binaries already up to date on $target (sha256=${manifest_sha%"${manifest_sha#????????????}"})"
      return 0
    fi
  fi

  remote_cmd='
    set -eu
    install -d -m 0755 -o root -g root /opt/green-infra /opt/green-infra/lib /usr/local/bin
    stage_lib="/opt/green-infra/lib/.stage.$$"
    rm -rf "$stage_lib"
    mkdir -p "$stage_lib"
    tar --no-same-owner --no-same-permissions -C "$stage_lib" -xf -
    chown root:root "$stage_lib"/*
    chmod 0755 "$stage_lib"/*
    mv -f "$stage_lib"/* /opt/green-infra/lib/
    rmdir "$stage_lib"
  '
  if [ "$mode" = "proxy" ]; then
    tar -C "$TMP_STAGE/lib" -cf - ld-linux-x86-64.so.2 libc.so.6 libm.so.6 libgcc_s.so.1 libresolv.so.2 \
      | ssh_via_ctrl "$target" "sh -c '$remote_cmd'"
    tar -C "$TMP_STAGE/bins" -cf - "$@" \
      | ssh_via_ctrl "$target" "set -eu; stage=\"/usr/local/bin/.stage.\$\$\"; rm -rf \"\$stage\"; mkdir -p \"\$stage\"; tar --no-same-owner --no-same-permissions -C \"\$stage\" -xf -; chown root:root /usr/local/bin \"\$stage\"/*; chmod 0755 /usr/local/bin \"\$stage\"/*; mv -f \"\$stage\"/* /usr/local/bin/; rmdir \"\$stage\"; printf '%s\n' '$manifest_sha' > /opt/green-infra/.manifest.sha256"
  else
    tar -C "$TMP_STAGE/lib" -cf - ld-linux-x86-64.so.2 libc.so.6 libm.so.6 libgcc_s.so.1 libresolv.so.2 \
      | ssh_mesh "$target" "sh -c '$remote_cmd'"
    tar -C "$TMP_STAGE/bins" -cf - "$@" \
      | ssh_mesh "$target" "set -eu; stage=\"/usr/local/bin/.stage.\$\$\"; rm -rf \"\$stage\"; mkdir -p \"\$stage\"; tar --no-same-owner --no-same-permissions -C \"\$stage\" -xf -; chown root:root /usr/local/bin \"\$stage\"/*; chmod 0755 /usr/local/bin \"\$stage\"/*; mv -f \"\$stage\"/* /usr/local/bin/; rmdir \"\$stage\"; printf '%s\n' '$manifest_sha' > /opt/green-infra/.manifest.sha256"
  fi
}

relay_one_peer() {
  vm="$1"
  ula="$2"
  wg_ip="$3"
  ctrl_vpc_ip="$4"
  mesh_pub="$5"
  shift 5
  # Remaining args: binary names to deploy to this peer

  relay_target="$wg_ip"
  use_proxy=0
  if ! ssh_mesh "$wg_ip" "hostname" >/dev/null 2>&1; then
    relay_target="$ula"
    use_proxy=1
    if ssh_via_ctrl "$ula" "hostname" >/dev/null 2>&1; then
      log "  $vm already reachable on internal ULA SSH ($ula) via laptop ProxyCommand (skipping reset)"
    else
      peer_boot="$TMP_STAGE/$vm-startup.sh"
      write_internal_peer_startup "$peer_boot" "$ula" "$mesh_pub"
      mark_for_scrub "$vm"
      gcloud compute instances add-metadata "$vm" \
        --project="$PROJECT" --zone="$ZONE" \
        --metadata-from-file="startup-script=$peer_boot"
      gcloud compute instances reset "$vm" --project="$PROJECT" --zone="$ZONE"

      log "  waiting for $vm internal ULA SSH ($ula) via laptop ProxyCommand..."
      i=0
      while [ "$i" -lt 45 ]; do
        if ssh_via_ctrl "$ula" "hostname" >/dev/null 2>&1; then
          break
        fi
        i=$((i + 1))
        sleep 4
      done
      scrub_startup_metadata "$vm"
      [ "$i" -lt 45 ] || die "timed out waiting for $vm internal ULA SSH ($ula)"
    fi
  fi

  # Stream cached wireguard-tools + libtss2 .debs from node-ctrl and self-contained runtime+binaries over ProxyCommand/wg0.
  if [ "$use_proxy" -eq 1 ]; then
    ssh_mesh fd10:100::1 "tar -C /var/cache/green-infra-stage/debs -cf - ." \
      | ssh_via_ctrl "$relay_target" "mkdir -p /var/cache/green-infra-stage/debs && tar --no-same-owner -C /var/cache/green-infra-stage/debs -xf -"
    deploy_runtime_and_bins proxy "$relay_target" "$@"
    peer_pub="$(ssh_via_ctrl "$relay_target" "sh -s" <<EOF
set -eu
umask 077
if ! command -v wg >/dev/null 2>&1; then
  dpkg -i /var/cache/green-infra-stage/debs/wireguard-tools_*.deb >/dev/null
fi
command -v wg >/dev/null 2>&1 || { echo "wg missing after dpkg install" >&2; exit 1; }
need_tss2=0
for pkg in $TSS2_PKGS; do
  st="\$(dpkg-query -W -f='\${Status}' "\$pkg" 2>/dev/null || true)"
  case "\$st" in
    *"install ok installed"*) ;;
    *) need_tss2=1; break ;;
  esac
done
if [ "\$need_tss2" -eq 1 ]; then
  DEBIAN_FRONTEND=noninteractive dpkg -i /var/cache/green-infra-stage/debs/tpm-udev_*.deb /var/cache/green-infra-stage/debs/libtss2-*.deb >/dev/null
  ldconfig
fi
[ -f /var/lib/systemd/credential.secret ] || systemd-creds setup >/dev/null 2>&1 || true
mkdir -p /etc/wireguard /etc/systemd/system/ssh.service.d
chmod 0700 /etc/wireguard
if [ ! -s /etc/wireguard/wg0.key ]; then
  wg genkey > /etc/wireguard/wg0.key
  chmod 0600 /etc/wireguard/wg0.key
fi
wg pubkey < /etc/wireguard/wg0.key > /etc/wireguard/wg0.pub
chmod 0644 /etc/wireguard/wg0.pub
PEER_KEY="\$(tr -d '\r\n' < /etc/wireguard/wg0.key)"
cat > /etc/wireguard/wg0.conf <<WGCONF
[Interface]
Address = $wg_ip/64
MTU = $WG_MTU
PrivateKey = \$PEER_KEY

[Peer]
PublicKey = $CTRL_PUB
Endpoint = [$ctrl_vpc_ip]:$WG_PORT
AllowedIPs = fd10:100::/64
PersistentKeepalive = 25
WGCONF
chmod 0600 /etc/wireguard/wg0.conf
unset PEER_KEY
systemctl enable --now wg-quick@wg0.service
printf '[Unit]\nAfter=wg-quick@wg0.service\nWants=wg-quick@wg0.service\n' > /etc/systemd/system/ssh.service.d/wg0.conf
printf 'ListenAddress %s\nPermitRootLogin prohibit-password\nPasswordAuthentication no\nKbdInteractiveAuthentication no\n' '$wg_ip' > /etc/ssh/sshd_config.d/99-green-infra-internal.conf
systemctl daemon-reload
systemctl restart ssh.service
tr -d '\r\n' < /etc/wireguard/wg0.pub
EOF
)"
  else
    deploy_runtime_and_bins direct "$wg_ip" "$@"
    need_tss2="$(ssh_mesh "$wg_ip" "sh -s" <<EOF
need=0
for pkg in $TSS2_PKGS; do
  st="\$(dpkg-query -W -f='\${Status}' "\$pkg" 2>/dev/null || true)"
  case "\$st" in
    *"install ok installed"*) ;;
    *) need=1; break ;;
  esac
done
printf '%s\n' "\$need"
EOF
)"
    if [ "$need_tss2" = "1" ]; then
      ssh_mesh fd10:100::1 "tar -C /var/cache/green-infra-stage/debs -cf - ." \
        | ssh_mesh "$wg_ip" "mkdir -p /var/cache/green-infra-stage/debs && tar --no-same-owner -C /var/cache/green-infra-stage/debs -xf -"
      ssh_mesh "$wg_ip" "DEBIAN_FRONTEND=noninteractive dpkg -i /var/cache/green-infra-stage/debs/tpm-udev_*.deb /var/cache/green-infra-stage/debs/libtss2-*.deb >/dev/null && ldconfig"
      log "  installed libtss2 vTPM2 runtime .debs on $vm"
    fi
    ssh_mesh "$wg_ip" "[ -f /var/lib/systemd/credential.secret ] || systemd-creds setup >/dev/null 2>&1 || true"
    peer_pub="$(ssh_mesh "$wg_ip" "tr -d '\r\n' < /etc/wireguard/wg0.pub")"
  fi

  case "$vm" in
    node-observability)
      OBS_PUB="$peer_pub"
      printf '%s\n' "$OBS_PUB" > "$WG_DIR/obs.pub"
      chmod 0644 "$WG_DIR/obs.pub"
      ;;
    node-vcs)
      VCS_PUB="$peer_pub"
      printf '%s\n' "$VCS_PUB" > "$WG_DIR/vcs.pub"
      chmod 0644 "$WG_DIR/vcs.pub"
      ;;
  esac
  reconcile_ctrl_wg0
  i=0
  while [ "$i" -lt 20 ]; do
    if ssh_mesh "$wg_ip" "hostname" >/dev/null 2>&1; then
      break
    fi
    i=$((i + 1))
    sleep 2
  done
  [ "$i" -lt 20 ] || die "timed out waiting for $vm over wg0 ($wg_ip)"
  log "  relayed .debs + runtime + binaries to $vm; on-node wg0 $wg_ip (pub=$peer_pub) enrolled & verified on node-ctrl"
}

stage_and_relay_internal_nodes() {
  log "Step (d): Internal VPC relay via laptop ProxyCommand -> node-observability ($OBS_ULA) & node-vcs ($VCS_ULA)"
  if [ "$MODE" = "dry-run" ]; then
    log "  [plan] strip + patchelf staged copies of {node-ctrl,node-vcs,fabric,fabric-server,spindle,fabric-query,fabric-adapter} against bundled /opt/green-infra/lib glibc runtime (Debian 12 compat)"
    log "  [plan] stream role-scoped binaries + runtime libs + cached wireguard-tools .debs over laptop ProxyCommand (mesh SSH key NEVER copied to node-ctrl)"
    log "  [plan] generate wg0.key on-node for node-observability (::4) and node-vcs (::2); sync pubkeys onto node-ctrl via wg syncconf"
    log "  [plan] render all FabricO11y JSON configs locally with jq (zero remote jq dependency)"
    return 0
  fi

  mkdir -p "$TMP_STAGE/bins" "$TMP_STAGE/lib"
  for lib in /lib64/ld-linux-x86-64.so.2 /lib64/libc.so.6 /lib64/libm.so.6 /lib64/libgcc_s.so.1 /lib64/libresolv.so.2; do
    [ -r "$lib" ] || die "missing host runtime library: $lib"
    cp -L "$lib" "$TMP_STAGE/lib/$(basename "$lib")"
    chmod 0755 "$TMP_STAGE/lib/$(basename "$lib")"
  done

  for bin in node-ctrl node-vcs fabric fabric-server spindle fabric-query fabric-adapter; do
    src="$(resolve_bin "$bin")"
    cp "$src" "$TMP_STAGE/bins/$bin"
    chmod 0755 "$TMP_STAGE/bins/$bin"
    if command -v strip >/dev/null 2>&1; then
      strip --strip-unneeded "$TMP_STAGE/bins/$bin" 2>/dev/null || true
    fi
    run_patchelf \
      --set-interpreter /opt/green-infra/lib/ld-linux-x86-64.so.2 \
      --set-rpath /opt/green-infra/lib \
      "$TMP_STAGE/bins/$bin"
  done

  deploy_runtime_and_bins direct fd10:100::1 node-ctrl fabric spindle fabric-query fabric-adapter
  ssh_mesh fd10:100::1 "sh -s" <<EOF
set -eu
export DEBIAN_FRONTEND=noninteractive
mkdir -p /var/cache/green-infra-stage/debs/partial
cd /var/cache/green-infra-stage/debs
missing_debs=""
for pkg in wireguard-tools $TSS2_PKGS; do
  set -- /var/cache/green-infra-stage/debs/\${pkg}_*.deb
  if [ ! -f "\$1" ]; then
    missing_debs="\$missing_debs \$pkg"
  fi
done
if [ -n "\$missing_debs" ]; then
  apt-get update -qq
  apt-get download \$missing_debs
fi
need_tss2=0
for pkg in $TSS2_PKGS; do
  st="\$(dpkg-query -W -f='\${Status}' "\$pkg" 2>/dev/null || true)"
  case "\$st" in
    *"install ok installed"*) ;;
    *) need_tss2=1; break ;;
  esac
done
if [ "\$need_tss2" -eq 1 ]; then
  dpkg -i /var/cache/green-infra-stage/debs/tpm-udev_*.deb /var/cache/green-infra-stage/debs/libtss2-*.deb >/dev/null
  ldconfig
fi
[ -f /var/lib/systemd/credential.secret ] || systemd-creds setup >/dev/null 2>&1 || true
EOF

  mesh_pub="$(tr -d '\r\n' < "$SSH_PUB")"
  ctrl_vpc_ip="$(ssh_mesh fd10:100::1 'ip -6 -o addr show scope global | awk '\''$2!="wg0"{split($4,a,"/");print a[1];exit}'\''')"
  [ -n "$ctrl_vpc_ip" ] || ctrl_vpc_ip="$CTRL_EXT_IPV6"

  relay_one_peer node-observability "$OBS_ULA" "fd10:100::4" "$ctrl_vpc_ip" "$mesh_pub" \
    fabric fabric-server spindle fabric-query fabric-adapter
  relay_one_peer node-vcs "$VCS_ULA" "fd10:100::2" "$ctrl_vpc_ip" "$mesh_pub" \
    node-vcs fabric spindle fabric-query fabric-adapter
}

render_server_json() {
  out="$1"
  obs_orig="$2"
  ctrl_orig="$3"
  vcs_orig="$4"
  jq -n \
    --arg listen "[::1]:$FABRIC_PORT" \
    --arg obs "$obs_orig" \
    --arg ctrl "$ctrl_orig" \
    --arg vcs "$vcs_orig" '{
    listen: $listen,
    storage: "/var/lib/fabrico11y/canonical",
    projection: "/var/lib/fabrico11y/projection",
    quota_bytes: 2147483648,
    projection_quota_bytes: 2147483648,
    reader_credential_file: "/var/lib/fabrico11y/creds/reader.token",
    nodes: [
      { origin: $obs, credential_file: "/var/lib/fabrico11y/creds/node-observability.token" },
      { origin: $ctrl, credential_file: "/var/lib/fabrico11y/creds/node-ctrl.token" },
      { origin: $vcs, credential_file: "/var/lib/fabrico11y/creds/node-vcs.token" }
    ],
    engine_endpoint: null,
    max_connections: 16
  }' > "$out"
  chmod 0600 "$out"
}

render_spindle_json() {
  out="$1"
  cred_path="$2"
  authority="$3"
  if [ -n "$authority" ]; then
    jq -n \
      --arg ep "[::1]:$FABRIC_PORT" \
      --arg cred "$cred_path" \
      --arg auth "$authority" '{
      socket: "/run/fabrico11y/spindle.sock",
      storage: "/var/lib/fabrico11y/spindle",
      quota_bytes: 67108864,
      forwarding: {
        endpoint: $ep,
        credential_file: $cred,
        authority: $auth,
        reclaim_confirmed: false
      },
      max_connections: 16,
      client_timeout_ms: 500,
      files: [],
      journal: null,
      host: { interval_ms: 10000, filesystems: ["/var/lib/fabrico11y"] }
    }' > "$out"
  else
    jq -n '{
      socket: "/run/fabrico11y/spindle.sock",
      storage: "/var/lib/fabrico11y/spindle",
      quota_bytes: 67108864,
      max_connections: 16,
      client_timeout_ms: 500,
      files: [],
      journal: null,
      host: { interval_ms: 10000, filesystems: ["/var/lib/fabrico11y"] }
    }' > "$out"
  fi
  chmod 0600 "$out"
}

# Step (e): Configure node-observability (fd10:100::4) canonical FabricO11y receiver.
configure_observability() {
  log "Step (e): Configure node-observability (fd10:100::4): blkid -p safe 30G mount, server.json, socket-proxyd :$FABRIC_PORT, cgroup v2 bounds"
  if [ "$MODE" = "dry-run" ]; then
    log "  [plan] mount /dev/disk/by-id/google-disk-node-observability-30g (fallback google-observability-data) -> /var/lib/fabrico11y (ext4, noatime, 0700; blkid -p + lsblk PTTYPE guard)"
    log "  [plan] render /var/lib/fabrico11y/server.json locally with jq enrolling disjoint grants {spindle-node-observability, spindle-node-ctrl, spindle-node-vcs}"
    log "  [plan] bridge [fd10:100::4]:$FABRIC_PORT <-> [::1]:$FABRIC_PORT via systemd-socket-proxyd (preserving fabric-server loopback invariant)"
    log "  [plan] start fabric-server + spindle (Type=notify verified in binary) + fabric daemon in fabrico11y.slice (MemoryHigh=384M MemoryMax=512M CPUQuota=100% TasksMax=96)"
    return 0
  fi

  ssh_mesh fd10:100::4 "sh -s" <<'REMOTE'
set -eu
umask 077
DEV=""
for cand in /dev/disk/by-id/google-disk-node-observability-30g /dev/disk/by-id/google-observability-data; do
  if [ -b "$cand" ]; then DEV="$cand"; break; fi
done
[ -n "$DEV" ] || { echo "missing observability 30G disk" >&2; exit 1; }
PT="$(lsblk -ndo PTTYPE "$DEV" 2>/dev/null || true)"
FS="$(blkid -p -s TYPE -o value "$DEV" 2>/dev/null || true)"
if [ -z "$FS" ]; then
  [ -z "$PT" ] || { echo "refusing mkfs on partitioned disk $DEV (PTTYPE=$PT)" >&2; exit 1; }
  mkfs.ext4 -F -L fabrico11y "$DEV"
fi
mkdir -p /var/lib/fabrico11y
if ! mountpoint -q /var/lib/fabrico11y; then
  mount -o noatime "$DEV" /var/lib/fabrico11y
fi
UUID="$(blkid -p -s UUID -o value "$DEV")"
grep -q "/var/lib/fabrico11y" /etc/fstab || printf 'UUID=%s /var/lib/fabrico11y ext4 defaults,noatime,nofail 0 2\n' "$UUID" >> /etc/fstab

id -u fabrico11y >/dev/null 2>&1 || useradd --system --home-dir /var/lib/fabrico11y --shell /usr/sbin/nologin fabrico11y
install -d -m 0700 -o fabrico11y -g fabrico11y \
  /var/lib/fabrico11y /var/lib/fabrico11y/collector /var/lib/fabrico11y/scratch \
  /var/lib/fabrico11y/spindle /var/lib/fabrico11y/canonical /var/lib/fabrico11y/projection \
  /var/lib/fabrico11y/creds
REMOTE

  for tok in reader node-observability node-ctrl node-vcs; do
    scp_mesh "$FAB_DIR/$tok.token" fd10:100::4 "/var/lib/fabrico11y/creds/$tok.token"
  done
  render_server_json "$TMP_STAGE/server.json" "spindle-node-observability" "spindle-node-ctrl" "spindle-node-vcs"
  render_spindle_json "$TMP_STAGE/obs-spindle.json" "/var/lib/fabrico11y/creds/node-observability.token" ""
  scp_mesh "$TMP_STAGE/server.json" fd10:100::4 "/var/lib/fabrico11y/server.json"
  scp_mesh "$TMP_STAGE/obs-spindle.json" fd10:100::4 "/var/lib/fabrico11y/spindle.json"

  ssh_mesh fd10:100::4 "sh -s" <<EOF
set -eu
umask 077
chown fabrico11y:fabrico11y /var/lib/fabrico11y/creds/*.token /var/lib/fabrico11y/server.json /var/lib/fabrico11y/spindle.json
chmod 0600 /var/lib/fabrico11y/creds/*.token /var/lib/fabrico11y/server.json /var/lib/fabrico11y/spindle.json

PROXYD="/lib/systemd/systemd-socket-proxyd"
[ -x "\$PROXYD" ] || PROXYD="/usr/lib/systemd/systemd-socket-proxyd"
[ -x "\$PROXYD" ] || { echo "missing systemd-socket-proxyd" >&2; exit 1; }

cat > /etc/systemd/system/fabrico11y.slice <<'UNIT'
[Unit]
Description=FabricO11y cgroup v2 resource slice
[Slice]
MemoryHigh=384M
MemoryMax=512M
CPUQuota=100%
TasksMax=96
UNIT

cat > /etc/systemd/system/fabric-server.service <<'UNIT'
[Unit]
Description=FabricO11y canonical custody receiver (loopback-only)
After=local-fs.target
[Service]
Type=simple
User=fabrico11y
Group=fabrico11y
Slice=fabrico11y.slice
ExecStart=/usr/local/bin/fabric-server serve /var/lib/fabrico11y/server.json
Restart=on-failure
RestartSec=3s
NoNewPrivileges=true
MemoryHigh=384M
MemoryMax=512M
CPUQuota=100%
TasksMax=96
[Install]
WantedBy=multi-user.target
UNIT

cat > /etc/systemd/system/spindle.service <<'UNIT'
[Unit]
Description=FabricO11y local Spindle custody daemon
After=local-fs.target fabric-server.service
[Service]
Type=notify
NotifyAccess=main
TimeoutStartSec=30s
User=fabrico11y
Group=fabrico11y
Slice=fabrico11y.slice
RuntimeDirectory=fabrico11y
RuntimeDirectoryMode=0700
RuntimeDirectoryPreserve=yes
ExecStart=/usr/local/bin/spindle serve /var/lib/fabrico11y/spindle.json
Restart=on-failure
RestartSec=3s
NoNewPrivileges=true
MemoryHigh=384M
MemoryMax=512M
CPUQuota=100%
TasksMax=96
[Install]
WantedBy=multi-user.target
UNIT

cat > /etc/systemd/system/fabric-daemon.service <<'UNIT'
[Unit]
Description=FabricO11y host collector daemon
After=spindle.service
Wants=spindle.service
[Service]
Type=simple
User=fabrico11y
Group=fabrico11y
Slice=fabrico11y.slice
ExecStart=/usr/local/bin/fabric daemon --data-dir /var/lib/fabrico11y/collector --tmp-dir /var/lib/fabrico11y/scratch --spindle-socket /run/fabrico11y/spindle.sock
Restart=on-failure
RestartSec=3s
NoNewPrivileges=true
MemoryHigh=384M
MemoryMax=512M
CPUQuota=100%
TasksMax=96
[Install]
WantedBy=multi-user.target
UNIT

cat > /etc/systemd/system/fabrico11y-wg0-ingress.socket <<'UNIT'
[Unit]
Description=FabricO11y wg0 TCP ingress socket -> loopback fabric-server
After=wg-quick@wg0.service
[Socket]
ListenStream=[fd10:100::4]:$FABRIC_PORT
FreeBind=true
[Install]
WantedBy=sockets.target
UNIT

cat > /etc/systemd/system/fabrico11y-wg0-ingress.service <<UNIT
[Unit]
Description=FabricO11y wg0-to-loopback canonical receiver proxy
Requires=fabrico11y-wg0-ingress.socket fabric-server.service
After=fabrico11y-wg0-ingress.socket fabric-server.service
[Service]
ExecStart=\$PROXYD ::1:$FABRIC_PORT
DynamicUser=true
PrivateTmp=true
NoNewPrivileges=true
UNIT

systemctl daemon-reload
systemctl stop fabrico11y-wg0-ingress.service >/dev/null 2>&1 || true
systemctl enable --now fabric-server.service fabrico11y-wg0-ingress.socket spindle.service fabric-daemon.service
systemctl restart fabric-server.service spindle.service fabric-daemon.service
EOF
}

# Step (f): Configure collectors + forwarding on node-ctrl (::1) & node-vcs (::2), and deploy node-ctrl/node-vcs services.
configure_collector_node() {
  host="$1"
  tok_name="$2"
  authority="$3"

  render_spindle_json "$TMP_STAGE/$tok_name-spindle.json" "/var/lib/fabrico11y/creds/node.token" "$authority"
  scp_mesh "$FAB_DIR/$tok_name.token" "$host" "/root/.fab-node.token.stage"
  scp_mesh "$TMP_STAGE/$tok_name-spindle.json" "$host" "/root/.fab-spindle.json.stage"
  ssh_mesh "$host" "sh -s" <<EOF
set -eu
umask 077
id -u fabrico11y >/dev/null 2>&1 || useradd --system --home-dir /var/lib/fabrico11y --shell /usr/sbin/nologin fabrico11y
install -d -m 0700 -o fabrico11y -g fabrico11y \
  /var/lib/fabrico11y /var/lib/fabrico11y/collector /var/lib/fabrico11y/scratch \
  /var/lib/fabrico11y/spindle /var/lib/fabrico11y/creds
mv -f /root/.fab-node.token.stage /var/lib/fabrico11y/creds/node.token
mv -f /root/.fab-spindle.json.stage /var/lib/fabrico11y/spindle.json
chown fabrico11y:fabrico11y /var/lib/fabrico11y/creds/node.token /var/lib/fabrico11y/spindle.json
chmod 0600 /var/lib/fabrico11y/creds/node.token /var/lib/fabrico11y/spindle.json

PROXYD="/lib/systemd/systemd-socket-proxyd"
[ -x "\$PROXYD" ] || PROXYD="/usr/lib/systemd/systemd-socket-proxyd"

cat > /etc/systemd/system/fabrico11y-wg0-egress.socket <<'UNIT'
[Unit]
Description=FabricO11y loopback forwarding socket -> node-observability over wg0
[Socket]
ListenStream=[::1]:$FABRIC_PORT
[Install]
WantedBy=sockets.target
UNIT

cat > /etc/systemd/system/fabrico11y-wg0-egress.service <<UNIT
[Unit]
Description=FabricO11y loopback-to-wg0 forwarding proxy
Requires=fabrico11y-wg0-egress.socket
After=fabrico11y-wg0-egress.socket wg-quick@wg0.service
[Service]
ExecStart=\$PROXYD fd10:100::4:$FABRIC_PORT
DynamicUser=true
PrivateTmp=true
NoNewPrivileges=true
UNIT

cat > /etc/systemd/system/spindle.service <<'UNIT'
[Unit]
Description=FabricO11y local Spindle collector forwarding over wg0
After=fabrico11y-wg0-egress.socket wg-quick@wg0.service
Wants=fabrico11y-wg0-egress.socket
[Service]
Type=notify
NotifyAccess=main
TimeoutStartSec=30s
User=fabrico11y
Group=fabrico11y
RuntimeDirectory=fabrico11y
RuntimeDirectoryMode=0700
RuntimeDirectoryPreserve=yes
ExecStart=/usr/local/bin/spindle serve /var/lib/fabrico11y/spindle.json
Restart=on-failure
RestartSec=3s
NoNewPrivileges=true
MemoryHigh=128M
MemoryMax=192M
CPUQuota=50%
TasksMax=48
[Install]
WantedBy=multi-user.target
UNIT

cat > /etc/systemd/system/fabric-daemon.service <<'UNIT'
[Unit]
Description=FabricO11y host collector daemon
After=spindle.service
Wants=spindle.service
[Service]
Type=simple
User=fabrico11y
Group=fabrico11y
ExecStart=/usr/local/bin/fabric daemon --data-dir /var/lib/fabrico11y/collector --tmp-dir /var/lib/fabrico11y/scratch --spindle-socket /run/fabrico11y/spindle.sock
Restart=on-failure
RestartSec=3s
NoNewPrivileges=true
MemoryHigh=128M
MemoryMax=192M
CPUQuota=50%
TasksMax=48
[Install]
WantedBy=multi-user.target
UNIT

systemctl daemon-reload
systemctl stop fabrico11y-wg0-egress.service >/dev/null 2>&1 || true
systemctl enable --now fabrico11y-wg0-egress.socket spindle.service fabric-daemon.service
systemctl restart spindle.service fabric-daemon.service
EOF
}

query_spindle_origin() {
  host="$1"
  fallback="$2"
  i=0
  while [ "$i" -lt 10 ]; do
    orig="$(ssh_mesh "$host" "su -s /bin/sh fabrico11y -c '/usr/local/bin/spindle status /run/fabrico11y/spindle.sock'" 2>/dev/null | jq -r '.status.origin // empty' || true)"
    if [ -n "$orig" ]; then
      printf '%s\n' "$orig"
      return 0
    fi
    i=$((i + 1))
    sleep 1
  done
  printf '%s\n' "$fallback"
}

configure_ctrl_and_vcs() {
  log "Step (f): Mount vcs-data on node-vcs, reconcile spindle origins, deploy green-infra-ctrl & green-infra-vcs"
  if [ "$MODE" = "dry-run" ]; then
    log "  [plan] on node-observability: fetch authority as user fabrico11y (parsed locally via jq), reconcile live spindle origins, restart fabric-server & all 3 spindles"
    log "  [plan] on node-ctrl (fd10:100::1): fabrico11y-wg0-egress.socket ([::1]:$FABRIC_PORT -> [fd10:100::4]:$FABRIC_PORT) + green-infra-ctrl.service (:8080, :8443, --fabric-endpoint [::1]:$FABRIC_PORT)"
    log "  [plan] on node-vcs (fd10:100::2): blkid -p + PTTYPE guarded mount -> /var/lib/green-infra-vcs + fabrico11y-wg0-egress.socket + green-infra-vcs.service (:8081)"
    return 0
  fi

  authority=""
  i=0
  while [ "$i" -lt 15 ]; do
    authority="$(ssh_mesh fd10:100::4 "su -s /bin/sh fabrico11y -c \"FABRIC_ENDPOINT='[::1]:$FABRIC_PORT' FABRIC_CREDENTIAL_FILE='/var/lib/fabrico11y/creds/reader.token' /usr/local/bin/fabric-query progress\"" 2>/dev/null | jq -r '.authority // empty' || true)"
    if [ -n "$authority" ]; then
      break
    fi
    i=$((i + 1))
    sleep 2
  done
  [ -n "$authority" ] || die "failed to query canonical authority from node-observability"
  log "  canonical authority on node-observability: $authority"

  configure_collector_node fd10:100::1 node-ctrl "$authority"
  configure_collector_node fd10:100::2 node-vcs "$authority"

  # Parse each node's live auto-generated spindle origin locally via jq and enroll in server.json.
  obs_origin="$(query_spindle_origin fd10:100::4 spindle-node-observability)"
  ctrl_origin="$(query_spindle_origin fd10:100::1 spindle-node-ctrl)"
  vcs_origin="$(query_spindle_origin fd10:100::2 spindle-node-vcs)"
  log "  enrolling live spindle origins (obs=$obs_origin ctrl=$ctrl_origin vcs=$vcs_origin)"

  render_server_json "$TMP_STAGE/server-enrolled.json" "$obs_origin" "$ctrl_origin" "$vcs_origin"
  render_spindle_json "$TMP_STAGE/obs-spindle-fwd.json" "/var/lib/fabrico11y/creds/node-observability.token" "$authority"
  scp_mesh "$TMP_STAGE/server-enrolled.json" fd10:100::4 "/var/lib/fabrico11y/server.json.new"
  scp_mesh "$TMP_STAGE/obs-spindle-fwd.json" fd10:100::4 "/var/lib/fabrico11y/spindle.json.new"

  ssh_mesh fd10:100::4 "sh -s" <<'REMOTE'
set -eu
chown fabrico11y:fabrico11y /var/lib/fabrico11y/server.json.new /var/lib/fabrico11y/spindle.json.new
chmod 0600 /var/lib/fabrico11y/server.json.new /var/lib/fabrico11y/spindle.json.new
mv -f /var/lib/fabrico11y/server.json.new /var/lib/fabrico11y/server.json
mv -f /var/lib/fabrico11y/spindle.json.new /var/lib/fabrico11y/spindle.json
systemctl restart fabric-server.service spindle.service
REMOTE

  # Restart ctrl & vcs spindles after enrollment so forwarding connects immediately without backoff (H6).
  ssh_mesh fd10:100::1 "systemctl restart spindle.service"
  ssh_mesh fd10:100::2 "systemctl restart spindle.service"

  # Deploy green-infra-ctrl.service on node-ctrl. Runs as least-privilege green-infra-ctrl user,
  # polling canonical cluster frontiers via [::1]:17440 egress proxy -> [fd10:100::4]:17440 (H7: intentionally
  # isolated from fabrico11y 0700 local collector dir).
  scp_mesh "$FAB_DIR/reader.token" fd10:100::1 "/root/.fab-reader.token.stage"
  ssh_mesh fd10:100::1 "sh -s" <<EOF
set -eu
umask 077
id -u green-infra-ctrl >/dev/null 2>&1 || useradd --system --home-dir /var/lib/green-infra-ctrl --shell /usr/sbin/nologin green-infra-ctrl
install -d -m 0755 -o root -g root /etc/green-infra
install -d -m 0750 -o root -g green-infra-ctrl /etc/green-infra/sealed
install -d -m 0700 -o green-infra-ctrl -g green-infra-ctrl /var/lib/green-infra-ctrl /etc/green-infra/creds
mv -f /root/.fab-reader.token.stage /etc/green-infra/creds/fabrico11y-reader.token
chown green-infra-ctrl:green-infra-ctrl /etc/green-infra/creds/fabrico11y-reader.token
chmod 0600 /etc/green-infra/creds/fabrico11y-reader.token

cat > /etc/systemd/system/green-infra-ctrl.service <<'UNIT'
[Unit]
Description=green-infra node-ctrl control plane, governor & canonical telemetry proxy
After=wg-quick@wg0.service fabrico11y-wg0-egress.socket
Wants=wg-quick@wg0.service fabrico11y-wg0-egress.socket
[Service]
Type=simple
User=green-infra-ctrl
Group=green-infra-ctrl
ExecStart=/usr/local/bin/node-ctrl --bind [fd10:100::1]:8080 --quic-bind [fd10:100::1]:8443 --project $PROJECT --db /var/lib/green-infra-ctrl/leases.sqlite --fabric-endpoint [::1]:$FABRIC_PORT --fabric-reader-cred-file /etc/green-infra/creds/fabrico11y-reader.token
Restart=on-failure
RestartSec=3s
ProtectSystem=strict
ReadWritePaths=/var/lib/green-infra-ctrl
ProtectHome=true
PrivateTmp=true
NoNewPrivileges=true
MemoryHigh=192M
MemoryMax=256M
CPUQuota=100%
TasksMax=64
[Install]
WantedBy=multi-user.target
UNIT
systemctl daemon-reload
systemctl enable --now green-infra-ctrl.service
systemctl restart green-infra-ctrl.service
EOF

  # Mount vcs-data (blkid -p + lsblk PTTYPE guarded) and deploy green-infra-vcs.service on node-vcs.
  ssh_mesh fd10:100::2 "sh -s" <<'REMOTE'
set -eu
umask 077
DEV=""
for cand in /dev/disk/by-id/google-disk-node-vcs-20g /dev/disk/by-id/google-vcs-data; do
  if [ -b "$cand" ]; then DEV="$cand"; break; fi
done
[ -n "$DEV" ] || { echo "missing vcs 20G disk" >&2; exit 1; }
PT="$(lsblk -ndo PTTYPE "$DEV" 2>/dev/null || true)"
FS="$(blkid -p -s TYPE -o value "$DEV" 2>/dev/null || true)"
if [ -z "$FS" ]; then
  [ -z "$PT" ] || { echo "refusing mkfs on partitioned disk $DEV (PTTYPE=$PT)" >&2; exit 1; }
  mkfs.ext4 -F -L green-infra-vcs "$DEV"
fi
mkdir -p /var/lib/green-infra-vcs
if ! mountpoint -q /var/lib/green-infra-vcs; then
  mount -o noatime "$DEV" /var/lib/green-infra-vcs
fi
UUID="$(blkid -p -s UUID -o value "$DEV")"
grep -q "/var/lib/green-infra-vcs" /etc/fstab || printf 'UUID=%s /var/lib/green-infra-vcs ext4 defaults,noatime,nofail 0 2\n' "$UUID" >> /etc/fstab

id -u green-infra-vcs >/dev/null 2>&1 || useradd --system --home-dir /var/lib/green-infra-vcs --shell /usr/sbin/nologin green-infra-vcs
install -d -m 0755 -o root -g root /etc/green-infra
install -d -m 0750 -o root -g green-infra-vcs /etc/green-infra/sealed
chown green-infra-vcs:green-infra-vcs /var/lib/green-infra-vcs
chmod 0700 /var/lib/green-infra-vcs

cat > /etc/systemd/system/green-infra-vcs.service <<'UNIT'
[Unit]
Description=green-infra node-vcs authoritative VCS + Drive packed store
After=wg-quick@wg0.service local-fs.target
Wants=wg-quick@wg0.service
[Service]
Type=simple
User=green-infra-vcs
Group=green-infra-vcs
ExecStart=/usr/local/bin/node-vcs --bind [fd10:100::2]:8081 --data-dir /var/lib/green-infra-vcs --ctrl-ci-webhook http://[fd10:100::1]:8080/v1/ci/push --ctrl-quic [fd10:100::1]:8443
Restart=on-failure
RestartSec=3s
ProtectSystem=strict
ReadWritePaths=/var/lib/green-infra-vcs
ProtectHome=true
PrivateTmp=true
NoNewPrivileges=true
MemoryHigh=384M
MemoryMax=512M
CPUQuota=150%
TasksMax=96
[Install]
WantedBy=multi-user.target
UNIT
systemctl daemon-reload
systemctl enable --now green-infra-vcs.service
systemctl restart green-infra-vcs.service
REMOTE
}

verify_mesh() {
  log "Verification summary:"
  if [ "$MODE" = "dry-run" ]; then
    log "  [plan] assert node-ctrl retains IPv6 default route (ip -6 route show default)"
    log "  [plan] curl -sf -g http://[fd10:100::1]:8080/health"
    log "  [plan] curl -sf -g http://[fd10:100::2]:8081/v1/stats"
    log "  [plan] curl -sf -g http://[fd10:100::1]:8080/v1/telemetry | jq '{online, canonical_online, canonical_endpoint, canonical_frontiers, secrets}'"
    log "DRY-RUN COMPLETE (zero local or GCP mutations performed)."
    return 0
  fi

  ssh_mesh fd10:100::1 "ip -6 route show default | grep -q default" || die "node-ctrl lost IPv6 default route!"
  i=0
  while [ "$i" -lt 20 ]; do
    if curl -sf -g "http://[fd10:100::1]:8080/health" >/dev/null 2>&1 \
      && curl -sf -g "http://[fd10:100::2]:8081/v1/stats" >/dev/null 2>&1 \
      && curl -sf -g "http://[fd10:100::1]:8080/v1/telemetry" 2>/dev/null | jq -e '.canonical_online == true and ((.canonical_frontiers | keys | length) >= 3)' >/dev/null 2>&1; then
      break
    fi
    i=$((i + 1))
    sleep 2
  done
  curl -sf -g "http://[fd10:100::1]:8080/health" | jq .
  curl -sf -g "http://[fd10:100::2]:8081/v1/stats" | jq .
  curl -sf -g "http://[fd10:100::1]:8080/v1/telemetry" | jq '{online, canonical_online, canonical_endpoint, canonical_authority, canonical_frontiers, canonical_error, secrets}'
  log "APPLY COMPLETE."
}

check_prereqs
ensure_credentials
bootstrap_node_ctrl
configure_local_wg0
wait_for_ctrl_wg0
stage_and_relay_internal_nodes
configure_observability
configure_ctrl_and_vcs
verify_mesh
