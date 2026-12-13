use crate::auth::GcpAuthConfig;
use crate::cli_secrets::{SecretsSubcommand, parse_secrets_args};
use alloc::borrow::ToOwned;
use alloc::string::String;
use thiserror::Error;

const DEFAULT_PROJECT_ID: &str = "moiric";

/// Explicit snapshot of environment variables read by the shell.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EnvSnapshot {
    pub quota_project: Option<String>,
    pub impersonate_sa: Option<String>,
    pub vault_dir: Option<String>,
}

/// Options for the `plan` subcommand.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanOptions {
    pub project_id: String,
    pub dot: bool,
}

/// Options for the read-only live `diff` subcommand.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffOptions {
    pub project_id: String,
    pub auth: GcpAuthConfig,
}

/// Options for the mutating `apply` subcommand (requires explicit `--confirm-apply`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApplyOptions {
    pub project_id: String,
    pub auth: GcpAuthConfig,
    pub wal_path: Option<String>,
    pub confirm_apply: bool,
}

/// Parsed CLI command ready for execution by the imperative shell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CliCommand {
    HelpTopLevel,
    HelpAuthCheck,
    HelpPlan,
    HelpDiff,
    HelpApply,
    AuthCheck(GcpAuthConfig),
    Plan(PlanOptions),
    Diff(DiffOptions),
    Apply(ApplyOptions),
    Secrets(SecretsSubcommand),
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum CliParseError {
    #[error("unknown subcommand: {0}")]
    UnknownSubcommand(String),

    #[error("unknown flag for {subcommand}: {flag}")]
    UnknownFlag {
        subcommand: &'static str,
        flag: String,
    },

    #[error("--quota-project requires a non-empty PROJECT_ID")]
    MissingQuotaProjectValue,

    #[error("--project requires a non-empty PROJECT_ID")]
    MissingProjectValue,

    #[error("--impersonate-sa requires a Service Account email")]
    MissingImpersonateSaValue,

    #[error("--wal requires a non-empty file path")]
    MissingWalPathValue,

    #[error("{0}")]
    Secrets(String),
}

/// Parses CLI arguments and an explicit [`EnvSnapshot`] with zero ambient I/O.
pub fn parse_args(args: &[String], env: &EnvSnapshot) -> Result<CliCommand, CliParseError> {
    let mut iter = args.iter();
    match iter.next().map(String::as_str) {
        Some("auth-check") => parse_auth_check(iter, env),
        Some("plan") => parse_plan(iter, env),
        Some("diff") => parse_diff(iter, env),
        Some("apply") => parse_apply(iter, env),
        Some("secrets") => parse_secrets_args(iter, env)
            .map(CliCommand::Secrets)
            .map_err(CliParseError::Secrets),
        Some("--help" | "-h") | None => Ok(CliCommand::HelpTopLevel),
        Some(other) => Err(CliParseError::UnknownSubcommand(other.to_owned())),
    }
}

fn parse_auth_check<'a>(
    mut iter: impl Iterator<Item = &'a String>,
    env: &EnvSnapshot,
) -> Result<CliCommand, CliParseError> {
    let mut quota_project = non_empty(env.quota_project.as_deref());
    let mut impersonate_service_account = non_empty(env.impersonate_sa.as_deref());

    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--quota-project" => {
                quota_project = Some(next_val(
                    &mut iter,
                    CliParseError::MissingQuotaProjectValue,
                )?)
            }
            "--impersonate-sa" => {
                impersonate_service_account = Some(next_val(
                    &mut iter,
                    CliParseError::MissingImpersonateSaValue,
                )?);
            }
            "--help" | "-h" => return Ok(CliCommand::HelpAuthCheck),
            unknown => {
                return Err(CliParseError::UnknownFlag {
                    subcommand: "auth-check",
                    flag: unknown.to_owned(),
                });
            }
        }
    }

    Ok(CliCommand::AuthCheck(GcpAuthConfig {
        quota_project,
        impersonate_service_account,
    }))
}

fn parse_plan<'a>(
    mut iter: impl Iterator<Item = &'a String>,
    env: &EnvSnapshot,
) -> Result<CliCommand, CliParseError> {
    let mut project_id =
        non_empty(env.quota_project.as_deref()).unwrap_or_else(|| DEFAULT_PROJECT_ID.to_owned());
    let mut dot = false;

    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--project" => project_id = next_val(&mut iter, CliParseError::MissingProjectValue)?,
            "--dot" => dot = true,
            "--help" | "-h" => return Ok(CliCommand::HelpPlan),
            unknown => {
                return Err(CliParseError::UnknownFlag {
                    subcommand: "plan",
                    flag: unknown.to_owned(),
                });
            }
        }
    }
    Ok(CliCommand::Plan(PlanOptions { project_id, dot }))
}

fn parse_diff<'a>(
    mut iter: impl Iterator<Item = &'a String>,
    env: &EnvSnapshot,
) -> Result<CliCommand, CliParseError> {
    let mut project_id =
        non_empty(env.quota_project.as_deref()).unwrap_or_else(|| DEFAULT_PROJECT_ID.to_owned());
    let mut quota_project = non_empty(env.quota_project.as_deref());
    let mut impersonate_service_account = non_empty(env.impersonate_sa.as_deref());

    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--project" => project_id = next_val(&mut iter, CliParseError::MissingProjectValue)?,
            "--quota-project" => {
                quota_project = Some(next_val(
                    &mut iter,
                    CliParseError::MissingQuotaProjectValue,
                )?)
            }
            "--impersonate-sa" => {
                impersonate_service_account = Some(next_val(
                    &mut iter,
                    CliParseError::MissingImpersonateSaValue,
                )?);
            }
            "--help" | "-h" => return Ok(CliCommand::HelpDiff),
            unknown => {
                return Err(CliParseError::UnknownFlag {
                    subcommand: "diff",
                    flag: unknown.to_owned(),
                });
            }
        }
    }
    if quota_project.is_none() {
        quota_project = Some(project_id.clone());
    }
    Ok(CliCommand::Diff(DiffOptions {
        project_id,
        auth: GcpAuthConfig {
            quota_project,
            impersonate_service_account,
        },
    }))
}

fn parse_apply<'a>(
    mut iter: impl Iterator<Item = &'a String>,
    env: &EnvSnapshot,
) -> Result<CliCommand, CliParseError> {
    let mut project_id =
        non_empty(env.quota_project.as_deref()).unwrap_or_else(|| DEFAULT_PROJECT_ID.to_owned());
    let mut quota_project = non_empty(env.quota_project.as_deref());
    let mut impersonate_service_account = non_empty(env.impersonate_sa.as_deref());
    let mut wal_path = None;
    let mut confirm_apply = false;

    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--project" => project_id = next_val(&mut iter, CliParseError::MissingProjectValue)?,
            "--quota-project" => {
                quota_project = Some(next_val(
                    &mut iter,
                    CliParseError::MissingQuotaProjectValue,
                )?)
            }
            "--impersonate-sa" => {
                impersonate_service_account = Some(next_val(
                    &mut iter,
                    CliParseError::MissingImpersonateSaValue,
                )?);
            }
            "--wal" => wal_path = Some(next_val(&mut iter, CliParseError::MissingWalPathValue)?),
            "--confirm-apply" => confirm_apply = true,
            "--help" | "-h" => return Ok(CliCommand::HelpApply),
            unknown => {
                return Err(CliParseError::UnknownFlag {
                    subcommand: "apply",
                    flag: unknown.to_owned(),
                });
            }
        }
    }
    if quota_project.is_none() {
        quota_project = Some(project_id.clone());
    }
    Ok(CliCommand::Apply(ApplyOptions {
        project_id,
        auth: GcpAuthConfig {
            quota_project,
            impersonate_service_account,
        },
        wal_path,
        confirm_apply,
    }))
}

fn next_val<'a>(
    iter: &mut impl Iterator<Item = &'a String>,
    err: CliParseError,
) -> Result<String, CliParseError> {
    match iter.next() {
        Some(v) if !v.trim().is_empty() => Ok(v.trim().to_owned()),
        _ => Err(err),
    }
}

fn non_empty(value: Option<&str>) -> Option<String> {
    value.filter(|v| !v.trim().is_empty()).map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    fn s(items: &[&str]) -> Vec<String> {
        items.iter().map(|i| (*i).to_owned()).collect()
    }

    #[test]
    fn parse_args_combines_env_defaults_with_cli_overrides() {
        let env = EnvSnapshot {
            quota_project: Some("moiric".to_owned()),
            impersonate_sa: Some("env-sa@moiric.iam.gserviceaccount.com".to_owned()),
            vault_dir: None,
        };
        let cmd = parse_args(
            &s(&[
                "auth-check",
                "--impersonate-sa",
                "cli-sa@moiric.iam.gserviceaccount.com",
            ]),
            &env,
        )
        .unwrap();
        assert_eq!(
            cmd,
            CliCommand::AuthCheck(GcpAuthConfig {
                quota_project: Some("moiric".to_owned()),
                impersonate_service_account: Some(
                    "cli-sa@moiric.iam.gserviceaccount.com".to_owned()
                ),
            })
        );
    }

    #[test]
    fn parse_args_supports_plan_diff_and_apply_safety_flag() {
        let env = EnvSnapshot::default();
        assert_eq!(
            parse_args(&s(&["plan", "--project", "moiric", "--dot"]), &env).unwrap(),
            CliCommand::Plan(PlanOptions {
                project_id: "moiric".to_owned(),
                dot: true
            })
        );
        let diff = parse_args(&s(&["diff", "--project", "moiric"]), &env).unwrap();
        assert!(matches!(diff, CliCommand::Diff(d) if d.project_id == "moiric"));
        let apply = parse_args(
            &s(&["apply", "--project", "moiric", "--confirm-apply"]),
            &env,
        )
        .unwrap();
        assert!(matches!(apply, CliCommand::Apply(a) if a.confirm_apply));
        let unconfirmed = parse_args(&s(&["apply"]), &env).unwrap();
        assert!(matches!(unconfirmed, CliCommand::Apply(a) if !a.confirm_apply));
    }

    #[test]
    fn parse_args_rejects_missing_flag_values_and_unknown_commands() {
        let env = EnvSnapshot::default();
        assert_eq!(
            parse_args(&s(&["bogus"]), &env),
            Err(CliParseError::UnknownSubcommand("bogus".to_owned()))
        );
        assert_eq!(
            parse_args(&s(&["apply", "--wal"]), &env),
            Err(CliParseError::MissingWalPathValue)
        );
    }
}
