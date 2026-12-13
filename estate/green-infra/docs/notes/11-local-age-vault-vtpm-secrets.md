# 11 — Local `age` Vault & GCE Shielded vTPM 2.0 (`systemd-creds`) Secrets Automation

- **Jujutsu Change ID:** `vvttovwt`
- **Entry Points:** [`crates/secrets/`](../../crates/secrets/), [`crates/reconciler/src/cli_secrets.rs`](../../crates/reconciler/src/cli_secrets.rs), [`src/secrets_cmd.rs`](../../src/secrets_cmd.rs), [`crates/node-ctrl/src/secrets_posture.rs`](../../crates/node-ctrl/src/secrets_posture.rs), [`crates/cockpit-leptos/src/views/app_views.rs`](../../crates/cockpit-leptos/src/views/app_views.rs), [`scripts/bootstrap-gcp-mesh.sh`](../../scripts/bootstrap-gcp-mesh.sh)

## Decision Summary: Why Custom `crates/secrets` Over Adopting `unnamed-systems/nix-secrets`

Before building our own vault, we audited `https://github.com/unnamed-systems/nix-secrets` (`v0.5.4`) from source and concluded it is a poor fit for `green-infra` for architectural, licensing, and security reasons:

1. **Debian 12 / Sans-I/O Architecture Mismatch & `EUPL-1.2` Copyleft:** Our live `moiric` cluster runs Debian 12 Bookworm with `scripts/bootstrap-gcp-mesh.sh` and strict `wg0`-only SSH (`ProxyCommand`), whereas `nix-secrets` couples Nix module evaluation to runtime `/run` activation binaries (`nix-secrets-activate`) without multi-node orchestration or unit-reload coordination, and uses `EUPL-1.2` (`Cargo.toml`).
2. **Insecure `/tmp` Plaintext Staging (`edit.rs:120-210`):** `nix-secrets edit` creates `env::temp_dir().join(".nix-secrets")` and decrypts plaintext into `secret_input_<name>_<pid>` via `fs::File::create` (inheriting default `umask`, typically `0644`).
3. **Silent `UID 0` / `GID 0` Fallback (`model.rs:78-96`):** `OwnerOrGroup::get_uid` and `get_gid` silently map unknown user/group names to `Uid::from_raw(0)` / `Gid::from_raw(0)` instead of failing, which misassigns ownership if service accounts or `DynamicUser=true` aren't materialized beforehand.
4. **Non-Atomic Rekey (`rekey.rs:107-113`):** Uses `OutputWriter::new(..., 0o644, ...)` with an explicit `// TODO: atomic` comment when overwriting `.age` files in place.
5. **Unzeroized UTF-8 Activation Map (`nix-secrets-activate/src/main.rs:93-125`):** Collects all decrypted secrets into a plain `HashMap<&Secret, String>` (no `Zeroizing`, rejects non-UTF-8 binary blobs via `String::from_utf8`).
6. **Directory Traversal Generation Pruning Bug (`nix-secrets-activate/src/main.rs:610-632`):** Computes `max` incrementally while iterating unordered `fs::read_dir(&gen_dir)`, comparing `max.checked_sub(res)` before the true maximum is known.

## What We Built & Why

### 1. Local `age` Vault (`crates/secrets`, `#![forbid(unsafe_code)]`)
- **Storage Layout:** `~/.local/state/green-infra/vault/` (`0700`, overridable via `GREEN_INFRA_VAULT_DIR` or `--vault-dir`):
  - `identity.age.key` (`0600`, local `age::x25519::Identity` — never checked into `jj` or copied to GCP VMs).
  - `identity.age.pub` (`0644`, public recipient `age1...`).
  - `manifest.json` (`0600`, metadata index with byte length, timestamp, and 8-hex-char BLAKE3 prefix only — zero plaintext).
  - `<secret-name>.age` (`0600`, ASCII-armored `age` ciphertexts written atomically via `O_CREAT|O_EXCL` temp file + `fsync` + `rename`).
- **Audited Primitives:** Uses `age 0.12.1` (`MIT OR Apache-2.0`), `zeroize::Zeroizing`, `ring::rand::SystemRandom`, and `blake3` — zero custom cryptography, zero `/tmp` plaintext staging, binary-safe (`&[u8]`), and strict filename validation (`^[a-z0-9_-]{1,64}$`).

### 2. Zero-Trust Placement, Disjoint Grants & Ordered `wg0` Sync
- **Placement Policy (`crates/secrets/src/policy.rs`):**
  - `llm-api-key` -> **ONLY** `node-ctrl` via vTPM 2.0 `systemd-creds encrypt --with-key=host+tpm2` (`/etc/green-infra/sealed/llm-api-key.cred`, `0400 root:root`, dir `0750 root:green-infra-ctrl`) + `LoadCredentialEncrypted=llm-api-key:/etc/green-infra/sealed/llm-api-key.cred` systemd drop-in.
  - `drive-access-token` -> **ONLY** `node-vcs` via vTPM 2.0 `LoadCredentialEncrypted=` (`/etc/green-infra/sealed/drive-access-token.cred`, `0400 root:root`, dir `0750 root:green-infra-vcs`).
  - `node-agent-harness` -> **FORBIDDEN** from holding any secret (`AgentHarnessForbidden`).
  - `fabrico11y-{reader,node-observability,node-ctrl,node-vcs}` -> Verified bitwise disjoint by full 32B BLAKE3 digest (`validate_disjoint_fabrico11y`) before syncing.
- **Receiver-First Sync Plan (`crates/secrets/src/sync_plan.rs`):** Enforces `stage_priority = 0` (`node-observability` `/var/lib/fabrico11y/creds/*.token` + `fabric-server.service` restart) before `stage_priority = 1` (collector/proxy nodes `node-ctrl` & `node-vcs` `spindle.service` / `green-infra-ctrl.service` restarts) and `stage_priority = 2` (vTPM 2.0 `LoadCredentialEncrypted=` drop-ins). Plaintext bytes flow strictly over `wg0` SSH stdin (`ProxyCommand` for internal peers; zero secrets in argv, env, or `/tmp`).

### 3. Debian 12 Shielded vTPM 2.0 (`libtss2` Air-Gapped Relay)
- GCE Shielded VMs (`node-ctrl`, `node-vcs`, `node-observability`) expose active vTPM 2.0 hardware (`/sys/class/tpmrm/tpmrm0`), so `systemd-creds has-tpm2` returns `yes` (`exit 0`). However, Debian 12 Bookworm (`systemd 252`) dynamically `dlopen()`s `libtss2-esys.so.0` / `libtss2-tcti-device.so.0` / `libtss2-rc.so.0`, which are `Suggests:` rather than preinstalled.
- [`scripts/bootstrap-gcp-mesh.sh`](../../scripts/bootstrap-gcp-mesh.sh) caches the closed Debian 12 set (`tpm-udev`, `libtss2-mu0`, `libtss2-rc0`, `libtss2-sys1`, `libtss2-tcti-cmd0`, `libtss2-tcti-device0`, `libtss2-tcti-mssim0`, `libtss2-tcti-swtpm0`, `libtss2-esys-3.0.2-0`) on `node-ctrl`, relays them cleanly to air-gapped `node-observability` and `node-vcs`, runs `ldconfig` + `systemd-creds setup`, and preserves `0750 root:green-infra-{ctrl,vcs}` on `/etc/green-infra/sealed`.
- Both `crates/node-ctrl/src/secrets_posture.rs` (`detect_tpm2`) and `crates/secrets/src/transport.rs` (`probe_node_audit`) require **both** `systemd-creds has-tpm2` exit `0` **and** `libtss2-esys.so.0` + `libtss2-tcti-device.so.0` so `tpm2_available` never false-positives when userspace TSS2 shared libraries are missing.

### 4. Metadata-Only `SecretsPosture` in `node-ctrl` & Leptos Cockpit
- `crates/node-ctrl/src/secrets_posture.rs` probes local vTPM 2.0 readiness (cached via `OnceLock`) and lists **only basenames** (never file bytes) under `/etc/green-infra/sealed` (`*.cred`) and `$CREDENTIALS_DIRECTORY`, exposing `secrets: SecretsPosture` on `/v1/telemetry` and rendering it inside the `Control Plane` app tab in [`crates/cockpit-leptos/src/views/app_views.rs`](../../crates/cockpit-leptos/src/views/app_views.rs).

## How to Inspect & Verify

```bash
# 1. Workspace gates + core zero-alloc check
cargo clippy --workspace --all-targets --offline --target-dir target -- -D warnings
cargo test --workspace --offline --target-dir target
cargo test -p core --release --offline --target-dir target -- --nocapture

# 2. Local vault status & receiver-first dry-run sync plan
green-infra secrets status
green-infra secrets sync

# 3. Live GCP moiric cluster audit + hardware vTPM2 host+tpm2 cross-host smoke test
green-infra secrets audit --vtpm2-smoke

# 4. Metadata-only telemetry posture over wg0 (zero secret bytes)
curl -sf -g "http://[fd10:100::1]:8080/v1/telemetry" | jq '{online, canonical_online, canonical_frontiers, secrets}'
```

## Reference Links
- [`age` Crate Documentation (`age 0.12.1`)](https://docs.rs/age/latest/age/)
- [`zeroize` Crate Documentation](https://docs.rs/zeroize/latest/zeroize/)
- [`systemd-creds(1)` & `LoadCredentialEncrypted=`](https://www.freedesktop.org/software/systemd/man/latest/systemd-creds.html)
- [Google Cloud Shielded VM vTPM Documentation](https://cloud.google.com/compute/shielded-vm/docs/shielded-vm)
