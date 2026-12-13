use google_cloud_auth::credentials::{Builder, CacheableResource, Credentials, impersonated};
use green_reconciler::auth::{
    AuthCoreError, AuthHeaderSnapshot, AuthStatus, CredentialStrategy, GcpAuthConfig,
    summarize_headers,
};
use http::{Extensions, header};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum GcpAuthShellError {
    #[error(transparent)]
    Core(#[from] AuthCoreError),

    #[error("failed to initialize GCP Application Default Credentials: {0}")]
    Build(#[from] google_cloud_auth::build_errors::Error),

    #[error("failed to mint GCP access token via ADC: {0}")]
    Credentials(#[from] google_cloud_auth::errors::CredentialsError),

    #[error("credential provider returned CacheableResource::NotModified on initial fetch")]
    UnexpectedNotModified,
}

/// Builds GCP [`Credentials`] from a pure [`CredentialStrategy`].
pub fn build_credentials_from_strategy(
    strategy: &CredentialStrategy,
) -> Result<Credentials, GcpAuthShellError> {
    let mut builder = Builder::default();
    if let Some(project) = strategy.quota_project() {
        builder = builder.with_quota_project_id(project);
    }
    let base_creds = builder.build()?;
    apply_strategy(base_creds, strategy)
}

/// Applies a [`CredentialStrategy`] onto a provided base [`Credentials`] handle.
pub fn apply_strategy(
    source_creds: Credentials,
    strategy: &CredentialStrategy,
) -> Result<Credentials, GcpAuthShellError> {
    match strategy {
        CredentialStrategy::ApplicationDefault { .. } => Ok(source_creds),
        CredentialStrategy::Impersonated {
            target_principal,
            quota_project,
        } => {
            let mut imp_builder = impersonated::Builder::from_source_credentials(source_creds)
                .with_target_principal(target_principal);
            if let Some(project) = quota_project.as_deref() {
                imp_builder = imp_builder.with_quota_project_id(project);
            }
            Ok(imp_builder.build()?)
        }
    }
}

/// Executes ADC (and optional impersonation) against GCP and returns a redaction-safe [`AuthStatus`].
pub async fn verify_adc(config: GcpAuthConfig) -> Result<AuthStatus, GcpAuthShellError> {
    let strategy = config.into_strategy()?;
    let creds = build_credentials_from_strategy(&strategy)?;

    let headers = match creds.headers(Extensions::new()).await? {
        CacheableResource::New { data, .. } => data,
        CacheableResource::NotModified => return Err(GcpAuthShellError::UnexpectedNotModified),
    };
    let universe_domain = creds.universe_domain().await;

    let snapshot = AuthHeaderSnapshot {
        authorization: headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok()),
        quota_project: headers
            .get("x-goog-user-project")
            .and_then(|v| v.to_str().ok()),
        universe_domain: universe_domain.as_deref(),
    };

    Ok(summarize_headers(
        snapshot,
        strategy.impersonated_principal(),
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use google_cloud_auth::credentials::anonymous;

    #[tokio::test]
    async fn apply_strategy_builds_impersonated_credentials_in_tokio_runtime() {
        let anon = anonymous::Builder::new().build();
        let strategy = CredentialStrategy::Impersonated {
            target_principal: "green-infra-deployer@moiric.iam.gserviceaccount.com".to_owned(),
            quota_project: Some("moiric".to_owned()),
        };

        assert!(apply_strategy(anon, &strategy).is_ok());
    }
}
