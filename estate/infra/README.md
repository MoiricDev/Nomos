# Estate Infrastructure Canon

Host declarations in `hosts.toml` replace the plaintext topology previously stored in `kmosoti/infra`.

- **Secrets.** Private keys, HMAC credentials, and service-account JSON keys live strictly in the hybrid `age` vault (`/data/nomos-vault` mirrored to `gs://moiric-nomos-vault`) and are referenced by `cipher://` URI.
- **Archive Custody.** The full commit history of `kmosoti/infra` (`7c2788ccffcea25495520fee123a8269eb30af4b`, 257 refs) is sealed in `infra-refs-2026-12-12.bundle.age` and verified via `git bundle verify` after round-trip download from `gs://moiric-nomos-vault/archive/`.
- **Cutover.** `g15-01` and `fedora-blade` join the kernel WireGuard mesh (`wg-nomos`, `fd59:b69b:eb21::/48`) during the S18 dual-run soak before Tailscale and DigitalOcean teardown.
