//! Boundary verification: leonardo-core tree purity, <=350 LOC/file, and historical Cargo parsing.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub fn repo_root() -> Result<PathBuf, String> {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest_dir
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| "cannot resolve repository root from CARGO_MANIFEST_DIR".into())
}

pub fn run() -> Result<(), String> {
    let root = repo_root()?;
    check_root_workspace(&root)?;
    check_core_purity(&root)?;
    check_line_limits(&root)?;
    check_historical_experiments(&root)?;
    println!("verify-boundaries: ALL CHECKS PASSED");
    Ok(())
}

fn check_root_workspace(root: &Path) -> Result<(), String> {
    let cargo_toml = fs::read_to_string(root.join("Cargo.toml"))
        .map_err(|e| format!("failed reading root Cargo.toml: {e}"))?;
    if !cargo_toml.contains("exclude = [\"experiments\"]") {
        return Err("root Cargo.toml must contain exclude = [\"experiments\"]".into());
    }
    Ok(())
}

fn check_core_purity(root: &Path) -> Result<(), String> {
    let core_toml = fs::read_to_string(root.join("crates/leonardo-core/Cargo.toml"))
        .map_err(|e| format!("failed reading crates/leonardo-core/Cargo.toml: {e}"))?;
    let allowed: BTreeSet<&str> = ["serde", "serde_json", "sha2"].into_iter().collect();
    let mut section = "";
    for raw in core_toml.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            section = line;
            if section == "[dev-dependencies]" || section == "[build-dependencies]" {
                return Err(format!("leonardo-core must not declare {section}"));
            }
            continue;
        }
        if section == "[dependencies]"
            && let Some((key, _)) = line.split_once('=')
        {
            let dep = key.trim().trim_end_matches(".workspace");
            if !allowed.contains(dep) {
                return Err(format!("unauthorized leonardo-core dependency: {dep}"));
            }
        }
    }

    let lib_rs = fs::read_to_string(root.join("crates/leonardo-core/src/lib.rs"))
        .map_err(|e| format!("failed reading leonardo-core/src/lib.rs: {e}"))?;
    if !lib_rs.contains("#![forbid(unsafe_code)]") {
        return Err("leonardo-core/src/lib.rs missing #![forbid(unsafe_code)]".into());
    }

    let forbidden_io = [
        "std::fs",
        "std::net",
        "std::process",
        "std::time::Instant",
        "std::time::SystemTime",
        "rusqlite",
    ];
    for file in collect_rs_files(&root.join("crates/leonardo-core"))? {
        let src = fs::read_to_string(&file)
            .map_err(|e| format!("failed reading {}: {e}", file.display()))?;
        if src.contains("unsafe ") || src.contains("unsafe{") {
            return Err(format!("unsafe code found in {}", file.display()));
        }
        for pat in forbidden_io {
            if src.contains(pat) {
                return Err(format!("Sans-I/O violation '{pat}' in {}", file.display()));
            }
        }
    }
    println!("  [ok] leonardo-core purity (#![forbid(unsafe_code)], Sans-I/O, deps={{serde,serde_json,sha2}})");
    Ok(())
}

fn check_line_limits(root: &Path) -> Result<(), String> {
    let mut files = collect_rs_files(&root.join("crates"))?;
    files.extend(collect_rs_files(&root.join("xtask"))?);
    let mut checked = 0usize;
    let mut max_lines = 0usize;
    for f in files {
        let content = fs::read_to_string(&f)
            .map_err(|e| format!("failed reading {}: {e}", f.display()))?;
        let lines = content.lines().count();
        max_lines = max_lines.max(lines);
        checked += 1;
        if lines > 350 {
            return Err(format!(
                "file {} has {lines} lines (hard cap 350)",
                f.strip_prefix(root).unwrap_or(&f).display()
            ));
        }
    }
    println!("  [ok] LOC cap <= 350 verified across {checked} Rust files (max={max_lines})");
    Ok(())
}

fn check_historical_experiments(root: &Path) -> Result<(), String> {
    let mut manifests = Vec::new();
    find_cargo_manifests(&root.join("experiments"), &mut manifests)?;
    manifests.sort();
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    for manifest in &manifests {
        let out = Command::new(&cargo)
            .args(["metadata", "--no-deps", "--offline", "--format-version", "1", "--manifest-path"])
            .arg(manifest)
            .output()
            .map_err(|e| format!("failed spawning cargo metadata: {e}"))?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            return Err(format!(
                "offline metadata failed for {}: {err}",
                manifest.display()
            ));
        }
    }
    println!("  [ok] {} historical experiments/**/Cargo.toml manifests parsed cleanly offline", manifests.len());
    Ok(())
}

fn collect_rs_files(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut out = Vec::new();
    if !dir.exists() {
        return Ok(out);
    }
    for entry in fs::read_dir(dir).map_err(|e| format!("read_dir {}: {e}", dir.display()))? {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().and_then(|n| n.to_str()) == Some("target") {
                continue;
            }
            out.extend(collect_rs_files(&path)?);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
    Ok(out)
}

fn find_cargo_manifests(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    if !dir.exists() {
        return Ok(());
    }
    for entry in fs::read_dir(dir).map_err(|e| format!("read_dir {}: {e}", dir.display()))? {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        if path.is_dir() {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if matches!(name, "target" | "runs" | ".auto") {
                continue;
            }
            find_cargo_manifests(&path, out)?;
        } else if path.file_name().and_then(|n| n.to_str()) == Some("Cargo.toml") {
            out.push(path);
        }
    }
    Ok(())
}
