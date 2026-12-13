use alloc::borrow::ToOwned;
use alloc::string::String;
use thiserror::Error;

const DEFAULT_UNIVERSE_DOMAIN: &str = "googleapis.com";

/// Raw user/environment configuration for GCP authentication.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GcpAuthConfig {
    /// Optional explicit quota/billing project override (`X-Goog-User-Project`).
    pub quota_project: Option<String>,
    /// Optional Service Account email to impersonate from the base ADC identity.
    pub impersonate_service_account: Option<String>,
}

/// Validated, normalized plan describing which credential strategy the shell must execute.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CredentialStrategy {
    ApplicationDefault {
        quota_project: Option<String>,
    },
    Impersonated {
        target_principal: String,
        quota_project: Option<String>,
    },
}

/// Borrowed snapshot of auth response headers passed from the shell into the core.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AuthHeaderSnapshot<'a> {
    pub authorization: Option<&'a str>,
    pub quota_project: Option<&'a str>,
    pub universe_domain: Option<&'a str>,
}

/// Non-secret summary of a verified GCP credential check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuthStatus {
    /// Auth scheme extracted from the `Authorization` header (e.g. `"Bearer"`).
    pub auth_scheme: String,
    /// Byte length of the token portion (proves a live token was minted without exposing it).
    pub token_bytes: usize,
    /// Active quota project (`x-goog-user-project`), if present.
    pub quota_project: Option<String>,
    /// Target Google Cloud universe domain (defaults to `"googleapis.com"`).
    pub universe_domain: String,
    /// Service Account principal being impersonated, if impersonation is enabled.
    pub impersonated_principal: Option<String>,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum AuthCoreError {
    #[error("invalid quota project id: {0:?}")]
    InvalidQuotaProject(String),

    #[error("invalid impersonation target service account email: {0:?}")]
    InvalidImpersonationTarget(String),

    #[error("credential provider returned headers without a valid Authorization header")]
    MissingAuthHeader,
}

impl GcpAuthConfig {
    /// Validates and normalizes config into a concrete [`CredentialStrategy`].
    pub fn into_strategy(self) -> Result<CredentialStrategy, AuthCoreError> {
        let quota_project = match self.quota_project {
            Some(raw) => Some(validate_quota_project(&raw)?),
            None => None,
        };

        match self.impersonate_service_account {
            Some(raw_sa) => {
                let target_principal = validate_service_account_email(&raw_sa)?;
                Ok(CredentialStrategy::Impersonated {
                    target_principal,
                    quota_project,
                })
            }
            None => Ok(CredentialStrategy::ApplicationDefault { quota_project }),
        }
    }
}

impl CredentialStrategy {
    pub fn quota_project(&self) -> Option<&str> {
        match self {
            Self::ApplicationDefault { quota_project }
            | Self::Impersonated { quota_project, .. } => quota_project.as_deref(),
        }
    }

    pub fn impersonated_principal(&self) -> Option<&str> {
        match self {
            Self::ApplicationDefault { .. } => None,
            Self::Impersonated {
                target_principal, ..
            } => Some(target_principal.as_str()),
        }
    }
}

fn validate_quota_project(raw: &str) -> Result<String, AuthCoreError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_whitespace) {
        return Err(AuthCoreError::InvalidQuotaProject(raw.to_owned()));
    }
    Ok(trimmed.to_owned())
}

pub fn validate_service_account_email(raw: &str) -> Result<String, AuthCoreError> {
    let trimmed = raw.trim();
    let valid = !trimmed.is_empty()
        && !trimmed.chars().any(char::is_whitespace)
        && matches!(
            trimmed.split_once('@'),
            Some((local, domain)) if !local.is_empty() && domain.contains('.')
        );
    if !valid {
        return Err(AuthCoreError::InvalidImpersonationTarget(raw.to_owned()));
    }
    Ok(trimmed.to_owned())
}

/// Extracts strictly non-secret metadata from header slices returned by the shell.
pub fn summarize_headers(
    snapshot: AuthHeaderSnapshot<'_>,
    impersonated_principal: Option<&str>,
) -> Result<AuthStatus, AuthCoreError> {
    let raw_auth = snapshot
        .authorization
        .ok_or(AuthCoreError::MissingAuthHeader)?;

    let (scheme, token) = raw_auth
        .split_once(' ')
        .filter(|(s, t)| !s.is_empty() && !t.is_empty())
        .ok_or(AuthCoreError::MissingAuthHeader)?;

    Ok(AuthStatus {
        auth_scheme: scheme.to_owned(),
        token_bytes: token.len(),
        quota_project: snapshot
            .quota_project
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        universe_domain: snapshot
            .universe_domain
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(DEFAULT_UNIVERSE_DOMAIN)
            .to_owned(),
        impersonated_principal: impersonated_principal.map(str::to_owned),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::format;

    #[test]
    fn strategy_normalizes_and_validates_inputs() {
        let strategy = GcpAuthConfig {
            quota_project: Some(" moiric ".to_owned()),
            impersonate_service_account: Some(
                " green-infra-deployer@moiric.iam.gserviceaccount.com ".to_owned(),
            ),
        }
        .into_strategy()
        .unwrap();

        assert_eq!(
            strategy,
            CredentialStrategy::Impersonated {
                target_principal: "green-infra-deployer@moiric.iam.gserviceaccount.com".to_owned(),
                quota_project: Some("moiric".to_owned()),
            }
        );
    }

    #[test]
    fn strategy_rejects_malformed_sa_or_quota_project() {
        assert!(matches!(
            GcpAuthConfig {
                quota_project: None,
                impersonate_service_account: Some("not-an-email".to_owned()),
            }
            .into_strategy(),
            Err(AuthCoreError::InvalidImpersonationTarget(_))
        ));

        assert!(matches!(
            GcpAuthConfig {
                quota_project: None,
                impersonate_service_account: Some("foo@nodot".to_owned()),
            }
            .into_strategy(),
            Err(AuthCoreError::InvalidImpersonationTarget(_))
        ));

        assert!(matches!(
            GcpAuthConfig {
                quota_project: Some("  ".to_owned()),
                impersonate_service_account: None,
            }
            .into_strategy(),
            Err(AuthCoreError::InvalidQuotaProject(_))
        ));
    }

    #[test]
    fn summarize_headers_extracts_metadata_and_redacts_token() {
        let secret = "ya29.super-secret-do-not-leak-token-value";
        let auth_header = format!("Bearer {secret}");
        let status = summarize_headers(
            AuthHeaderSnapshot {
                authorization: Some(&auth_header),
                quota_project: Some("moiric"),
                universe_domain: None,
            },
            Some("green-infra-deployer@moiric.iam.gserviceaccount.com"),
        )
        .unwrap();

        assert_eq!(status.auth_scheme, "Bearer");
        assert_eq!(status.token_bytes, secret.len());
        assert_eq!(status.quota_project.as_deref(), Some("moiric"));
        assert_eq!(status.universe_domain, "googleapis.com");
        assert_eq!(
            status.impersonated_principal.as_deref(),
            Some("green-infra-deployer@moiric.iam.gserviceaccount.com")
        );

        let rendered = format!("{status:?}");
        assert!(!rendered.contains(secret), "secret leaked in Debug output");
    }

    #[test]
    fn summarize_headers_rejects_missing_or_malformed_auth() {
        assert_eq!(
            summarize_headers(
                AuthHeaderSnapshot {
                    authorization: None,
                    quota_project: None,
                    universe_domain: None,
                },
                None,
            ),
            Err(AuthCoreError::MissingAuthHeader)
        );

        assert_eq!(
            summarize_headers(
                AuthHeaderSnapshot {
                    authorization: Some("Bearer"),
                    quota_project: None,
                    universe_domain: None,
                },
                None,
            ),
            Err(AuthCoreError::MissingAuthHeader)
        );
    }
}
