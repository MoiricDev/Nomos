# Note 01b — Service Account Impersonation & Budget Guardrails

- **Nodes:** `node-cockpit` (laptop) impersonating `green-infra-deployer@moiric.iam.gserviceaccount.com`
- **`jj` Change:** `rnlpzoms` — `feat(auth): support service account impersonation via ADC`
- **Key Files:**
  - [`src/auth.rs`](../../src/auth.rs)
  - [`src/main.rs`](../../src/main.rs)

---

## Cloud Architecture Concepts Learned

1. **Human Login vs. Workload Identity Lifecycles:**
   - **Laptop (`node-cockpit`):** `gcloud auth application-default login` stores a long-lived OAuth2 refresh token. `google-cloud-auth` exchanges it on demand for 1-hour user tokens, and then calls `iamcredentials.googleapis.com:generateAccessToken` to mint 1-hour tokens for `green-infra-deployer`. You do **not** re-login before each deploy.
   - **24/7 Cloud VMs (`node-ctrl`, `node-vcs`, `node-agent-harness`):** Never use human logins or JSON keys. Each VM uses an attached GCP Service Account fetched from `http://metadata.google.internal` by the exact same `Builder::default()` code.

2. **Resource-Level IAM & Blast-Radius Isolation:**
   - `roles/iam.serviceAccountTokenCreator` was bound directly on `green-infra-deployer@moiric.iam.gserviceaccount.com` (resource-level), not at the project level—so your user doesn't implicitly impersonate unrelated SAs like `moiric-api-key`.
   - `green-infra-deployer` starts with minimal permissions (`roles/serviceusage.serviceUsageConsumer`, which supplies `serviceusage.services.use` required for `quota_project` billing) and only gains `compute`/`batch` roles in later phases.
   - `gcloud`'s `WARNING: This command is using service account impersonation...` is an intentional operator guardrail confirming the active execution identity and audit trail shifted from your human account to the SA.

3. **Composable Impersonation in `google-cloud-auth`:**
   - `impersonated::Builder::from_source_credentials(base_creds).with_target_principal(sa)` layers impersonation over ADC in memory without modifying `~/.config/gcloud/application_default_credentials.json`.
   - `impersonated::Builder::build()` also attaches `CredentialsWithAccessBoundary` automatically.
   - **Runtime gotcha observed:** Although `impersonated::Builder::build()` has a synchronous signature, it initializes `TokenCache::new(...)`, which spawns a background refresh task on Tokio—so `build_gcp_credentials` must be called inside a Tokio runtime (`#[tokio::main]` / `#[tokio::test]`).

4. **Billing Guardrail:**
   - Configured a \$40/mo Cloud Billing budget scoped to `projects/100746654771` (`moiric`) with thresholds at \$25 (62.5%), \$35 (87.5%), and \$40 (100% actual + forecasted).

---

## Inspect & Verify

```bash
# Unit tests (redaction, header parsing, principal validation)
cargo test --target-dir target

# Verify direct ADC vs impersonated SA
cargo run --target-dir target -- auth-check
cargo run --target-dir target -- auth-check --impersonate-sa green-infra-deployer@moiric.iam.gserviceaccount.com
```

---

## Learning Links

- **Service Account Impersonation (GCP Docs):** https://cloud.google.com/docs/authentication/use-service-account-impersonation
- **Metadata Server VM Auth (GCP Docs):** https://cloud.google.com/compute/docs/metadata/overview
- **Cloud Billing Budgets CLI (`gcloud billing budgets create`):** https://cloud.google.com/sdk/gcloud/reference/billing/budgets/create
- **`google_cloud_auth::credentials::impersonated` (`docs.rs`):** https://docs.rs/google-cloud-auth/latest/google_cloud_auth/credentials/impersonated/index.html
