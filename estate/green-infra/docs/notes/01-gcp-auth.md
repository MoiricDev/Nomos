# Note 01 — GCP Application Default Credentials & Quota Project Boundary

- **Nodes:** `node-cockpit` (ephemeral laptop workbench, authenticating to project `moiric` / `100746654771`)
- **`jj` Change:** `yyqkvqzx` — `feat(auth): add google-cloud-auth ADC foundation and auth-check command`
- **Key Files:**
  - [`src/auth.rs`](../../src/auth.rs)
  - [`src/main.rs`](../../src/main.rs)
  - [`Cargo.toml`](../../Cargo.toml)
  - [`.gitignore`](../../.gitignore)
  - [`AGENTS.md`](../../AGENTS.md)

---

## Cloud Architecture Concepts Learned

1. **Identity Abstraction (ADC vs. Static Key Files):**
   - `gcloud auth login` authenticates the CLI for a human operator; **`gcloud auth application-default login`** populates **Application Default Credentials (ADC)** at `~/.config/gcloud/application_default_credentials.json`.
   - `google-cloud-auth` discovers credentials automatically along the ADC chain:
     - Local laptop (`node-cockpit`): authorized-user ADC file (refreshed via OAuth2 PKCE).
     - GCP VMs (`node-ctrl`, `node-vcs`, `node-agent-harness`): **GCE Metadata Server** (`http://metadata.google.internal`) attached to the VM's IAM Service Account.
   - Result: the same Rust binary runs locally and on GCP without ever storing long-lived `service-account.json` private keys on disk.

2. **Caller Identity vs. Quota Consumer (`X-Goog-User-Project`):**
   - Every GCP API call carries both **who you are** (`Authorization: Bearer <token>`) and **whose API quota/billing applies** (`X-Goog-User-Project: moiric`).
   - Personal `@gmail.com` accounts have no parent GCP project. Without `billing/quota_project` / `set-quota-project`, requests fall into Google's shared `gcloud` OAuth client project (`32555940559`), causing noisy-neighbor `HTTP 429 RESOURCE_EXHAUSTED` stalls.
   - Binding `moiric` (`gcloud config set billing/quota_project moiric` and `gcloud auth application-default set-quota-project moiric`) isolates quota to our project.

3. **Default-Deny API Surface:**
   - GCP projects start with APIs disabled (`cloudresourcemanager.googleapis.com` had to be explicitly enabled on `moiric`).
   - In Phase 2 (`petgraph`), enabled service APIs will be explicit upstream nodes in the dependency DAG.

4. **Blast-Radius & Secret Hygiene:**
   - Kept GCP `cloud-platform` ADC strictly separate from the future 20 TB Google Drive credential (`drive.file` scope only).
   - In [`src/auth.rs`](../../src/auth.rs), `AuthStatus` extracts only `auth_scheme`, `token_bytes` (length), `quota_project`, and `universe_domain`, never logging or storing raw bearer tokens or `HeaderMap`s.
   - `google_cloud_auth::credentials::Builder::default().build()` is synchronous; `credentials.headers(Extensions::new()).await` returns `CacheableResource<HeaderMap>` backed by an in-memory `EntityTag` cache for automatic token refresh.

---

## Inspect & Verify

```bash
# Unit tests (secret redaction + header parsing)
cargo test --target-dir target

# Live ADC check (never prints bearer token)
cargo run --target-dir target -- auth-check
```

---

## Learning Links

- **How Application Default Credentials (ADC) Works:** https://cloud.google.com/docs/authentication/application-default-credentials
- **Quota Project (`X-Goog-User-Project`) Concepts:** https://cloud.google.com/docs/quotas/set-quota-project
- **`google-cloud-auth` Crate Docs (`docs.rs`):** https://docs.rs/google-cloud-auth/latest/google_cloud_auth/
- **OAuth 2.0 PKCE (RFC 7636):** https://datatracker.ietf.org/doc/html/rfc7636
