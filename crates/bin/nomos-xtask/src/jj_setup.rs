//! Jujutsu workspace configuration and stack verification helpers.
//!
//! `cargo xtask jj-setup` installs `.config/jj/nomos.toml` into
//! `.jj/repo/config.toml` inside a managed marker block without clobbering
//! existing repository settings. `cargo xtask stack check --base <ref>`
//! delegates to [`crate::trust::check`] for trust-boundary verification.

use std::path::Path;

use crate::trust::{self, Report};

/// Path to the shared Nomos Jujutsu configuration relative to the repo root.
pub const NOMOS_JJ_CONFIG: &str = ".config/jj/nomos.toml";

const BEGIN_MARKER: &str = "# BEGIN NOMOS MANAGED CONFIG";
const END_MARKER: &str = "# END NOMOS MANAGED CONFIG";

/// Installs `.config/jj/nomos.toml` into `.jj/repo/config.toml` safely.
pub fn install_jj_config(root: &Path) -> Result<(), String> {
    let source_path = root.join(NOMOS_JJ_CONFIG);
    let source = std::fs::read_to_string(&source_path)
        .map_err(|e| format!("{}: {e}", source_path.display()))?;

    // Validate that the source config is well-formed TOML before touching `.jj/`.
    let _: toml::Value =
        toml::from_str(&source).map_err(|e| format!("{}: {e}", source_path.display()))?;

    let jj_repo_dir = root.join(".jj").join("repo");
    if !jj_repo_dir.is_dir() {
        return Err(format!(
            "{} does not exist; run inside a Jujutsu repository",
            jj_repo_dir.display()
        ));
    }

    let target_path = jj_repo_dir.join("config.toml");
    let existing = match std::fs::read_to_string(&target_path) {
        Ok(content) => content,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("{}: {e}", target_path.display())),
    };

    let updated = upsert_managed_block(&existing, &source);
    std::fs::write(&target_path, updated).map_err(|e| format!("{}: {e}", target_path.display()))
}

/// Checks the commit stack against `base` via the trust-boundary verifier.
pub fn stack_check(root: &Path, base: &str) -> Result<Report, String> {
    trust::check(root, base, false)
}

fn upsert_managed_block(existing: &str, managed: &str) -> String {
    let block = format!(
        "{BEGIN_MARKER}\n{}\n{END_MARKER}\n",
        managed.trim_end_matches('\n')
    );

    if let Some(start) = existing.find(BEGIN_MARKER)
        && let Some(end_rel) = existing[start..].find(END_MARKER)
    {
        let end = start + end_rel + END_MARKER.len();
        let after = existing[end..].trim_start_matches('\n');
        let before = existing[..start].trim_end_matches('\n');
        let mut out = String::new();
        if !before.is_empty() {
            out.push_str(before);
            out.push_str("\n\n");
        }
        out.push_str(&block);
        if !after.is_empty() {
            out.push('\n');
            out.push_str(after);
            if !after.ends_with('\n') {
                out.push('\n');
            }
        }
        return out;
    }

    let trimmed = existing.trim_end_matches('\n');
    if trimmed.is_empty() {
        block
    } else {
        format!("{trimmed}\n\n{block}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("nomos-jj-setup-{name}-{nanos}"));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn install_preserves_existing_config_and_is_idempotent() {
        let root = temp_dir("idempotent");
        std::fs::create_dir_all(root.join(".config/jj")).expect("mkdir .config/jj");
        std::fs::create_dir_all(root.join(".jj/repo")).expect("mkdir .jj/repo");

        std::fs::write(
            root.join(NOMOS_JJ_CONFIG),
            "[revset-aliases]\n\"stack()\" = \"ancestors(@, 5)\"\n",
        )
        .expect("write nomos.toml");
        std::fs::write(
            root.join(".jj/repo/config.toml"),
            "[user]\nname = \"Alice\"\n",
        )
        .expect("write existing config");

        install_jj_config(&root).expect("first install");
        let after_first =
            std::fs::read_to_string(root.join(".jj/repo/config.toml")).expect("read config");
        assert!(after_first.contains("[user]\nname = \"Alice\""));
        assert!(after_first.contains("\"stack()\" = \"ancestors(@, 5)\""));

        install_jj_config(&root).expect("second install");
        let after_second =
            std::fs::read_to_string(root.join(".jj/repo/config.toml")).expect("read config");
        assert_eq!(after_first, after_second);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn install_fails_without_jj_repo() {
        let root = temp_dir("no-jj");
        std::fs::create_dir_all(root.join(".config/jj")).expect("mkdir .config/jj");
        std::fs::write(root.join(NOMOS_JJ_CONFIG), "[revset-aliases]\n").expect("write");

        let err = install_jj_config(&root).expect_err("should fail without .jj/repo");
        assert!(err.contains(".jj/repo"));

        let _ = std::fs::remove_dir_all(&root);
    }
}
