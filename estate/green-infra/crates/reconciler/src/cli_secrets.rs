use crate::cli::EnvSnapshot;
use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::String;

/// Parsed `green-infra secrets <subcommand>` request (pure `#![no_std]` Sans-I/O).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SecretsSubcommand {
    Help,
    Init {
        vault_dir: Option<String>,
        import_state_dir: Option<String>,
    },
    Status {
        vault_dir: Option<String>,
    },
    Set {
        name: String,
        vault_dir: Option<String>,
        from_file: Option<String>,
        stdin: bool,
    },
    Sync {
        vault_dir: Option<String>,
        state_dir: Option<String>,
        filter: Option<String>,
        confirm_apply: bool,
    },
    Rotate {
        target: String,
        vault_dir: Option<String>,
        state_dir: Option<String>,
        confirm_apply: bool,
    },
    Audit {
        vault_dir: Option<String>,
        state_dir: Option<String>,
        vtpm2_smoke: bool,
    },
}

pub fn parse_secrets_args<'a>(
    mut iter: impl Iterator<Item = &'a String>,
    env: &EnvSnapshot,
) -> Result<SecretsSubcommand, String> {
    let default_vault = env
        .vault_dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    match iter.next().map(String::as_str) {
        Some("--help" | "-h") | None => Ok(SecretsSubcommand::Help),
        Some("init") => parse_init(iter, default_vault),
        Some("status") => parse_status(iter, default_vault),
        Some("set") => parse_set(iter, default_vault),
        Some("sync") => parse_sync(iter, default_vault),
        Some("rotate") => parse_rotate(iter, default_vault),
        Some("audit") => parse_audit(iter, default_vault),
        Some(other) => Err(format!("unknown secrets subcommand: {other}")),
    }
}

fn next_flag_val<'a>(
    iter: &mut impl Iterator<Item = &'a String>,
    flag: &str,
) -> Result<String, String> {
    match iter.next() {
        Some(v) if !v.trim().is_empty() => Ok(v.trim().to_owned()),
        _ => Err(format!("{flag} requires a non-empty value")),
    }
}

fn parse_init<'a>(
    mut iter: impl Iterator<Item = &'a String>,
    mut vault_dir: Option<String>,
) -> Result<SecretsSubcommand, String> {
    let mut import_state_dir = None;
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--vault-dir" => vault_dir = Some(next_flag_val(&mut iter, "--vault-dir")?),
            "--import-state-dir" => {
                import_state_dir = Some(next_flag_val(&mut iter, "--import-state-dir")?)
            }
            "--help" | "-h" => return Ok(SecretsSubcommand::Help),
            unknown => return Err(format!("unknown flag for secrets init: {unknown}")),
        }
    }
    Ok(SecretsSubcommand::Init {
        vault_dir,
        import_state_dir,
    })
}

fn parse_status<'a>(
    mut iter: impl Iterator<Item = &'a String>,
    mut vault_dir: Option<String>,
) -> Result<SecretsSubcommand, String> {
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--vault-dir" => vault_dir = Some(next_flag_val(&mut iter, "--vault-dir")?),
            "--help" | "-h" => return Ok(SecretsSubcommand::Help),
            unknown => return Err(format!("unknown flag for secrets status: {unknown}")),
        }
    }
    Ok(SecretsSubcommand::Status { vault_dir })
}

fn parse_set<'a>(
    mut iter: impl Iterator<Item = &'a String>,
    mut vault_dir: Option<String>,
) -> Result<SecretsSubcommand, String> {
    let name = iter
        .next()
        .filter(|s| !s.starts_with('-'))
        .ok_or_else(|| String::from("secrets set requires <SECRET_NAME>"))?
        .clone();
    let mut from_file = None;
    let mut stdin = false;
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--vault-dir" => vault_dir = Some(next_flag_val(&mut iter, "--vault-dir")?),
            "--from-file" => from_file = Some(next_flag_val(&mut iter, "--from-file")?),
            "--stdin" => stdin = true,
            "--help" | "-h" => return Ok(SecretsSubcommand::Help),
            unknown => return Err(format!("unknown flag for secrets set: {unknown}")),
        }
    }
    Ok(SecretsSubcommand::Set {
        name,
        vault_dir,
        from_file,
        stdin,
    })
}

fn parse_sync<'a>(
    mut iter: impl Iterator<Item = &'a String>,
    mut vault_dir: Option<String>,
) -> Result<SecretsSubcommand, String> {
    let mut state_dir = None;
    let mut filter = None;
    let mut confirm_apply = false;
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--vault-dir" => vault_dir = Some(next_flag_val(&mut iter, "--vault-dir")?),
            "--state-dir" => state_dir = Some(next_flag_val(&mut iter, "--state-dir")?),
            "--filter" => filter = Some(next_flag_val(&mut iter, "--filter")?),
            "--confirm-apply" => confirm_apply = true,
            "--help" | "-h" => return Ok(SecretsSubcommand::Help),
            unknown => return Err(format!("unknown flag for secrets sync: {unknown}")),
        }
    }
    Ok(SecretsSubcommand::Sync {
        vault_dir,
        state_dir,
        filter,
        confirm_apply,
    })
}

fn parse_rotate<'a>(
    mut iter: impl Iterator<Item = &'a String>,
    mut vault_dir: Option<String>,
) -> Result<SecretsSubcommand, String> {
    let target = iter
        .next()
        .filter(|s| !s.starts_with('-'))
        .ok_or_else(|| String::from("secrets rotate requires <fabrico11y|SECRET_NAME>"))?
        .clone();
    let mut state_dir = None;
    let mut confirm_apply = false;
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--vault-dir" => vault_dir = Some(next_flag_val(&mut iter, "--vault-dir")?),
            "--state-dir" => state_dir = Some(next_flag_val(&mut iter, "--state-dir")?),
            "--confirm-apply" => confirm_apply = true,
            "--help" | "-h" => return Ok(SecretsSubcommand::Help),
            unknown => return Err(format!("unknown flag for secrets rotate: {unknown}")),
        }
    }
    Ok(SecretsSubcommand::Rotate {
        target,
        vault_dir,
        state_dir,
        confirm_apply,
    })
}

fn parse_audit<'a>(
    mut iter: impl Iterator<Item = &'a String>,
    mut vault_dir: Option<String>,
) -> Result<SecretsSubcommand, String> {
    let mut state_dir = None;
    let mut vtpm2_smoke = false;
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--vault-dir" => vault_dir = Some(next_flag_val(&mut iter, "--vault-dir")?),
            "--state-dir" => state_dir = Some(next_flag_val(&mut iter, "--state-dir")?),
            "--vtpm2-smoke" => vtpm2_smoke = true,
            "--help" | "-h" => return Ok(SecretsSubcommand::Help),
            unknown => return Err(format!("unknown flag for secrets audit: {unknown}")),
        }
    }
    Ok(SecretsSubcommand::Audit {
        vault_dir,
        state_dir,
        vtpm2_smoke,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    fn s(items: &[&str]) -> Vec<String> {
        items.iter().map(|i| (*i).to_owned()).collect()
    }

    #[test]
    fn parses_secrets_subcommands_and_confirm_safety_flags() {
        let env = EnvSnapshot {
            quota_project: None,
            impersonate_sa: None,
            vault_dir: Some("/tmp/v".into()),
        };
        assert_eq!(
            parse_secrets_args(s(&["init", "--import-state-dir", "/tmp/st"]).iter(), &env).unwrap(),
            SecretsSubcommand::Init {
                vault_dir: Some("/tmp/v".into()),
                import_state_dir: Some("/tmp/st".into()),
            }
        );
        assert!(matches!(
            parse_secrets_args(s(&["set", "llm-api-key", "--stdin"]).iter(), &env).unwrap(),
            SecretsSubcommand::Set { name, stdin: true, .. } if name == "llm-api-key"
        ));
        assert!(matches!(
            parse_secrets_args(s(&["sync"]).iter(), &env).unwrap(),
            SecretsSubcommand::Sync {
                confirm_apply: false,
                ..
            }
        ));
        assert!(matches!(
            parse_secrets_args(s(&["rotate", "fabrico11y", "--confirm-apply"]).iter(), &env).unwrap(),
            SecretsSubcommand::Rotate { target, confirm_apply: true, .. } if target == "fabrico11y"
        ));
        assert!(matches!(
            parse_secrets_args(s(&["audit", "--vtpm2-smoke"]).iter(), &env).unwrap(),
            SecretsSubcommand::Audit {
                vtpm2_smoke: true,
                ..
            }
        ));
    }
}
