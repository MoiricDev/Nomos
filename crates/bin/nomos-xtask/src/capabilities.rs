//! Single-owner capability registry verifier (ADR 0022 §2).
//!
//! Reads `docs/architecture/capabilities.toml`, verifies that every `active`
//! capability's owning symbol exists in its owning crate, checks that
//! `consumers` obey the hexagonal layer dependency rules, and scans non-owner
//! crates under `crates/` for `forbid_redefinition` patterns.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Default path to the capability registry, relative to the repository root.
pub const REGISTRY_PATH: &str = "docs/architecture/capabilities.toml";

/// Default path to the semantic-mutant corpus, relative to the repository root.
pub const SEMANTIC_CORPUS_PATH: &str = "tests/semantic-mutants/corpus.toml";

/// Stable failure codes for capability registry verification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum CapabilityCode {
    /// A `forbid_redefinition` pattern was found outside the owning crate.
    CapabilityRedefined,
    /// An `active` capability's owning symbol was not found in its crate.
    CapabilityOwnerAbsent,
    /// A capability's layer or consumer violates the hexagonal dependency rule.
    CapabilityLayerViolation,
    /// An `active` capability lacks an `active` semantic-mutant anchor in `corpus.toml`.
    CapabilityUnanchoredByMutant,
    /// An `active` capability lacks a non-empty `api_surface` or `cli_command` (ADR 0040).
    CapabilityMissingSurface,
}

impl CapabilityCode {
    /// The stable kebab-case identifier.
    pub fn as_str(self) -> &'static str {
        match self {
            CapabilityCode::CapabilityRedefined => "capability-redefined",
            CapabilityCode::CapabilityOwnerAbsent => "capability-owner-absent",
            CapabilityCode::CapabilityLayerViolation => "capability-layer-violation",
            CapabilityCode::CapabilityUnanchoredByMutant => "capability-unanchored-by-mutant",
            CapabilityCode::CapabilityMissingSurface => "capability-missing-surface",
        }
    }

    fn prefix(self) -> &'static str {
        match self {
            CapabilityCode::CapabilityRedefined => "DUPLICATE",
            CapabilityCode::CapabilityOwnerAbsent => "MISSING",
            CapabilityCode::CapabilityLayerViolation => "FORBIDDEN",
            CapabilityCode::CapabilityUnanchoredByMutant => "UNANCHORED",
            CapabilityCode::CapabilityMissingSurface => "MISSING",
        }
    }
}

/// One capability registry violation.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct CapabilityViolation {
    /// Stable failure code.
    pub code: CapabilityCode,
    /// Capability identifier from `capabilities.toml`.
    pub capability: String,
    /// Human-readable detail.
    pub detail: String,
}

impl fmt::Display for CapabilityViolation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} [{}] {}: {}",
            self.code.prefix(),
            self.code.as_str(),
            self.capability,
            self.detail
        )
    }
}

/// Lifecycle status of a registered capability.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    /// Registered ahead of implementation; owner symbol is not required yet.
    Planned,
    /// Implemented; owner symbol must exist in its owning crate.
    Active,
}

/// One entry in `docs/architecture/capabilities.toml`.
#[derive(Debug, Clone, Deserialize)]
pub struct CapabilityEntry {
    /// Owning symbol path, starting with the crate name (e.g. `nomos-core::time::ClockStamp`).
    pub owner: String,
    /// Owning hexagon layer (`core`, `ports`, `app`, `adapters`, `bin`).
    pub layer: String,
    /// Whether the capability is `planned` or `active`.
    pub status: Status,
    /// Workspace crates that consume this capability.
    #[serde(default)]
    pub consumers: Vec<String>,
    /// Text patterns that must not appear in non-owner crates.
    #[serde(default)]
    pub forbid_redefinition: Vec<String>,
    /// Exported programmatic API entry point in `nomos-app` (ADR 0040).
    #[serde(default)]
    pub api_surface: String,
    /// Composable `nomos-ctl` CLI command exposing this capability (ADR 0040).
    #[serde(default)]
    pub cli_command: String,
    /// Active semantic-mutant identifiers (`SM-*`) that anchor this capability.
    #[serde(default)]
    pub semantic_mutants: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct SemanticCorpus {
    #[serde(default)]
    mutant: Vec<SemanticMutantRef>,
}

#[derive(Debug, Deserialize)]
struct SemanticMutantRef {
    id: String,
    status: String,
}

/// Parsed `docs/architecture/capabilities.toml`.
#[derive(Debug, Deserialize)]
pub struct Registry {
    /// Map from capability name to its entry.
    pub capabilities: BTreeMap<String, CapabilityEntry>,
}

/// Summary report from `cargo xtask capabilities check`.
#[derive(Debug, Serialize)]
pub struct CapabilityReport {
    /// Number of capabilities checked.
    pub checked: usize,
    /// Violations discovered.
    pub violations: Vec<CapabilityViolation>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Layer {
    Core,
    Ports,
    App,
    Adapters,
    Bin,
}

impl Layer {
    fn parse(s: &str) -> Option<Self> {
        match s {
            "core" => Some(Layer::Core),
            "ports" => Some(Layer::Ports),
            "app" => Some(Layer::App),
            "adapters" => Some(Layer::Adapters),
            "bin" => Some(Layer::Bin),
            _ => None,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Layer::Core => "core",
            Layer::Ports => "ports",
            Layer::App => "app",
            Layer::Adapters => "adapters",
            Layer::Bin => "bin",
        }
    }

    /// Returns whether `consumer` may depend on `provider` under ADR 0000.
    fn may_depend_on(self, provider: Layer) -> bool {
        match self {
            Layer::Core => provider == Layer::Core,
            Layer::Ports => provider == Layer::Core,
            Layer::App => matches!(provider, Layer::Core | Layer::Ports),
            Layer::Adapters => matches!(provider, Layer::Core | Layer::Ports),
            Layer::Bin => provider != Layer::Bin,
        }
    }
}

#[derive(Debug, Clone)]
struct CrateInfo {
    layer: Layer,
    dir: PathBuf,
}

/// Checks `docs/architecture/capabilities.toml` and `tests/semantic-mutants/corpus.toml` under `root`.
pub fn check(root: &Path) -> Result<CapabilityReport, String> {
    check_with_corpus(
        root,
        &root.join(REGISTRY_PATH),
        Some(&root.join(SEMANTIC_CORPUS_PATH)),
    )
}

/// Checks a specific registry TOML file against crates under `root/crates/`.
pub fn check_with_registry(root: &Path, registry_path: &Path) -> Result<CapabilityReport, String> {
    let default_corpus = root.join(SEMANTIC_CORPUS_PATH);
    let corpus = default_corpus.is_file().then_some(default_corpus.as_path());
    check_with_corpus(root, registry_path, corpus)
}

/// Checks a specific registry TOML file and optional semantic-mutant corpus under `root`.
pub fn check_with_corpus(
    root: &Path,
    registry_path: &Path,
    corpus_path: Option<&Path>,
) -> Result<CapabilityReport, String> {
    let raw = std::fs::read_to_string(registry_path)
        .map_err(|e| format!("{}: {e}", registry_path.display()))?;
    let registry: Registry =
        toml::from_str(&raw).map_err(|e| format!("{}: {e}", registry_path.display()))?;

    let active_mutants: Option<BTreeMap<String, String>> = match corpus_path {
        Some(path) => {
            let corpus_raw =
                std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
            let parsed: SemanticCorpus =
                toml::from_str(&corpus_raw).map_err(|e| format!("{}: {e}", path.display()))?;
            Some(
                parsed
                    .mutant
                    .into_iter()
                    .map(|m| (m.id, m.status))
                    .collect(),
            )
        }
        None => None,
    };

    let crates = discover_crates(&root.join("crates"))?;
    let mut violations = Vec::new();

    for (name, entry) in &registry.capabilities {
        let Some(owner_crate) = entry.owner.split("::").next().filter(|s| !s.is_empty()) else {
            violations.push(CapabilityViolation {
                code: CapabilityCode::CapabilityOwnerAbsent,
                capability: name.clone(),
                detail: format!("invalid owner path '{}'", entry.owner),
            });
            continue;
        };

        let declared_layer = match Layer::parse(&entry.layer) {
            Some(l) => l,
            None => {
                violations.push(CapabilityViolation {
                    code: CapabilityCode::CapabilityLayerViolation,
                    capability: name.clone(),
                    detail: format!("unknown layer '{}'", entry.layer),
                });
                continue;
            }
        };

        if let Some(info) = crates.get(owner_crate) {
            if info.layer != declared_layer {
                violations.push(CapabilityViolation {
                    code: CapabilityCode::CapabilityLayerViolation,
                    capability: name.clone(),
                    detail: format!(
                        "owner crate '{owner_crate}' is in layer '{}', not '{}'",
                        info.layer.as_str(),
                        declared_layer.as_str()
                    ),
                });
            }
            if entry.status == Status::Active && !owner_symbol_exists(&info.dir, &entry.owner)? {
                violations.push(CapabilityViolation {
                    code: CapabilityCode::CapabilityOwnerAbsent,
                    capability: name.clone(),
                    detail: format!(
                        "active owner symbol '{}' not found in {}",
                        entry.owner,
                        info.dir.display()
                    ),
                });
            }
        } else if entry.status == Status::Active {
            violations.push(CapabilityViolation {
                code: CapabilityCode::CapabilityOwnerAbsent,
                capability: name.clone(),
                detail: format!("owner crate '{owner_crate}' does not exist under crates/"),
            });
        }

        for consumer in &entry.consumers {
            let Some(consumer_info) = crates.get(consumer) else {
                continue;
            };
            if !consumer_info.layer.may_depend_on(declared_layer) {
                violations.push(CapabilityViolation {
                    code: CapabilityCode::CapabilityLayerViolation,
                    capability: name.clone(),
                    detail: format!(
                        "consumer '{consumer}' (layer '{}') may not depend on '{}' (layer '{}')",
                        consumer_info.layer.as_str(),
                        owner_crate,
                        declared_layer.as_str()
                    ),
                });
            }
        }

        if !entry.forbid_redefinition.is_empty() {
            scan_for_redefinitions(
                name,
                owner_crate,
                &entry.forbid_redefinition,
                &crates,
                &mut violations,
            )?;
        }

        if entry.status == Status::Active {
            if entry.api_surface.trim().is_empty() {
                violations.push(CapabilityViolation {
                    code: CapabilityCode::CapabilityMissingSurface,
                    capability: name.clone(),
                    detail: "active capability declares no `api_surface` (ADR 0040)".to_owned(),
                });
            }
            if entry.cli_command.trim().is_empty() {
                violations.push(CapabilityViolation {
                    code: CapabilityCode::CapabilityMissingSurface,
                    capability: name.clone(),
                    detail: "active capability declares no `cli_command` (ADR 0040)".to_owned(),
                });
            }
        }

        if entry.status == Status::Active
            && let Some(corpus_map) = &active_mutants
        {
            if entry.semantic_mutants.is_empty() {
                violations.push(CapabilityViolation {
                    code: CapabilityCode::CapabilityUnanchoredByMutant,
                    capability: name.clone(),
                    detail: "active capability declares no `semantic_mutants` anchor (ADR 0033)"
                        .to_owned(),
                });
            } else {
                for sm_id in &entry.semantic_mutants {
                    match corpus_map.get(sm_id) {
                        None => violations.push(CapabilityViolation {
                            code: CapabilityCode::CapabilityUnanchoredByMutant,
                            capability: name.clone(),
                            detail: format!(
                                "semantic mutant `{sm_id}` not found in {SEMANTIC_CORPUS_PATH}"
                            ),
                        }),
                        Some(status) if status != "active" => {
                            violations.push(CapabilityViolation {
                                code: CapabilityCode::CapabilityUnanchoredByMutant,
                                capability: name.clone(),
                                detail: format!(
                                    "semantic mutant `{sm_id}` has status `{status}`, expected `active`"
                                ),
                            });
                        }
                        Some(_) => {}
                    }
                }
            }
        }
    }

    violations.sort();
    Ok(CapabilityReport {
        checked: registry.capabilities.len(),
        violations,
    })
}

fn discover_crates(crates_root: &Path) -> Result<BTreeMap<String, CrateInfo>, String> {
    let mut map = BTreeMap::new();
    if !crates_root.is_dir() {
        return Ok(map);
    }
    let layer_dirs =
        std::fs::read_dir(crates_root).map_err(|e| format!("{}: {e}", crates_root.display()))?;
    for layer_entry in layer_dirs {
        let layer_entry = layer_entry.map_err(|e| e.to_string())?;
        let layer_path = layer_entry.path();
        if !layer_path.is_dir() {
            continue;
        }
        let Some(layer_name) = layer_path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let Some(layer) = Layer::parse(layer_name) else {
            continue;
        };
        let crate_dirs =
            std::fs::read_dir(&layer_path).map_err(|e| format!("{}: {e}", layer_path.display()))?;
        for crate_entry in crate_dirs {
            let crate_entry = crate_entry.map_err(|e| e.to_string())?;
            let crate_path = crate_entry.path();
            if !crate_path.is_dir() || !crate_path.join("Cargo.toml").is_file() {
                continue;
            }
            if let Some(crate_name) = crate_path.file_name().and_then(|n| n.to_str()) {
                map.insert(
                    crate_name.to_owned(),
                    CrateInfo {
                        layer,
                        dir: crate_path,
                    },
                );
            }
        }
    }
    Ok(map)
}

fn owner_symbol_exists(crate_dir: &Path, owner: &str) -> Result<bool, String> {
    let Some(symbol) = owner.split("::").last().filter(|s| !s.is_empty()) else {
        return Ok(false);
    };
    let src_dir = crate_dir.join("src");
    if !src_dir.is_dir() {
        return Ok(false);
    }
    let mut rs_files = Vec::new();
    collect_rs_files(&src_dir, &mut rs_files)?;

    let patterns = [
        format!("pub struct {symbol}"),
        format!("pub enum {symbol}"),
        format!("pub trait {symbol}"),
        format!("pub fn {symbol}"),
        format!("pub mod {symbol}"),
        format!("pub type {symbol}"),
        format!("pub const {symbol}"),
        format!("pub static {symbol}"),
    ];

    for file in rs_files {
        let content =
            std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        for line in content.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with("//") {
                continue;
            }
            if patterns
                .iter()
                .any(|pat| contains_token_prefix(trimmed, pat))
            {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

fn contains_token_prefix(line: &str, pat: &str) -> bool {
    let Some(idx) = line.find(pat) else {
        return false;
    };
    let after = &line[idx + pat.len()..];
    match after.chars().next() {
        None => true,
        Some(c) => !c.is_alphanumeric() && c != '_',
    }
}

fn scan_for_redefinitions(
    cap_name: &str,
    owner_crate: &str,
    patterns: &[String],
    crates: &BTreeMap<String, CrateInfo>,
    violations: &mut Vec<CapabilityViolation>,
) -> Result<(), String> {
    let mut seen = BTreeSet::new();
    for (crate_name, info) in crates {
        // Skip the owning crate and `nomos-xtask` (which holds verifier test fixtures).
        if crate_name == owner_crate || crate_name == "nomos-xtask" {
            continue;
        }
        let mut rs_files = Vec::new();
        let src_dir = info.dir.join("src");
        if src_dir.is_dir() {
            collect_rs_files(&src_dir, &mut rs_files)?;
        }
        for file in rs_files {
            let content =
                std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
            for (line_no, line) in content.lines().enumerate() {
                let trimmed = line.trim();
                if trimmed.starts_with("//") {
                    continue;
                }
                for pat in patterns {
                    if trimmed.contains(pat.as_str()) {
                        let key = (file.clone(), line_no + 1, pat.clone());
                        if seen.insert(key) {
                            violations.push(CapabilityViolation {
                                code: CapabilityCode::CapabilityRedefined,
                                capability: cap_name.to_owned(),
                                detail: format!(
                                    "found forbidden pattern '{pat}' in {}:{}",
                                    file.display(),
                                    line_no + 1
                                ),
                            });
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        if path.is_dir() {
            collect_rs_files(&path, out)?;
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
    out.sort();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_workspace(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("nomos-cap-test-{name}-{nanos}"));
        std::fs::create_dir_all(&dir).expect("create temp workspace");
        dir
    }

    fn write_crate(root: &Path, layer: &str, name: &str, lib_rs: &str) {
        let src = root.join("crates").join(layer).join(name).join("src");
        std::fs::create_dir_all(&src).expect("create crate src");
        std::fs::write(
            root.join("crates")
                .join(layer)
                .join(name)
                .join("Cargo.toml"),
            format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\n"),
        )
        .expect("write Cargo.toml");
        std::fs::write(src.join("lib.rs"), lib_rs).expect("write lib.rs");
    }

    #[test]
    fn repo_capabilities_registry_passes() {
        let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let root = manifest_dir
            .parent()
            .and_then(|p| p.parent())
            .and_then(|p| p.parent())
            .expect("repo root");
        let report = check(root).expect("check repo capabilities");
        assert!(
            report.violations.is_empty(),
            "unexpected violations: {:?}",
            report.violations
        );
        assert!(report.checked >= 6);
    }

    #[test]
    fn active_owner_present_and_consumers_valid_passes() {
        let root = temp_workspace("valid");
        write_crate(&root, "core", "nomos-core", "pub struct ClockStamp;\n");
        write_crate(&root, "app", "nomos-app", "pub fn run() {}\n");
        let reg = root.join("capabilities.toml");
        std::fs::write(
            &reg,
            r#"
[capabilities.clock-stamp]
owner = "nomos-core::ClockStamp"
layer = "core"
status = "active"
api_surface = "nomos-app::capabilities::compare_clock_stamps"
cli_command = "nomos-ctl clock compare"
consumers = ["nomos-app"]
forbid_redefinition = ["struct ClockStamp"]
"#,
        )
        .expect("write registry");

        let report = check_with_registry(&root, &reg).expect("check");
        assert!(report.violations.is_empty(), "{:?}", report.violations);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn negative_control_redefinition_outside_owner() {
        let root = temp_workspace("redefined");
        write_crate(&root, "core", "nomos-core", "pub struct ClockStamp;\n");
        write_crate(&root, "app", "nomos-app", "struct ClockStamp;\n");
        let reg = root.join("capabilities.toml");
        std::fs::write(
            &reg,
            r#"
[capabilities.clock-stamp]
owner = "nomos-core::ClockStamp"
layer = "core"
status = "active"
api_surface = "nomos-app::capabilities::compare_clock_stamps"
cli_command = "nomos-ctl clock compare"
consumers = ["nomos-app"]
forbid_redefinition = ["struct ClockStamp"]
"#,
        )
        .expect("write registry");

        let report = check_with_registry(&root, &reg).expect("check");
        assert_eq!(report.violations.len(), 1);
        assert_eq!(
            report.violations[0].code,
            CapabilityCode::CapabilityRedefined
        );
        assert!(
            report.violations[0]
                .to_string()
                .starts_with("DUPLICATE [capability-redefined]")
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn negative_control_active_owner_absent() {
        let root = temp_workspace("absent");
        write_crate(&root, "core", "nomos-core", "pub struct Other;\n");
        let reg = root.join("capabilities.toml");
        std::fs::write(
            &reg,
            r#"
[capabilities.clock-stamp]
owner = "nomos-core::time::ClockStamp"
layer = "core"
status = "active"
api_surface = "nomos-app::capabilities::compare_clock_stamps"
cli_command = "nomos-ctl clock compare"
consumers = []
forbid_redefinition = []
"#,
        )
        .expect("write registry");

        let report = check_with_registry(&root, &reg).expect("check");
        assert_eq!(report.violations.len(), 1);
        assert_eq!(
            report.violations[0].code,
            CapabilityCode::CapabilityOwnerAbsent
        );
        assert!(
            report.violations[0]
                .to_string()
                .starts_with("MISSING [capability-owner-absent]")
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn negative_control_layer_violation() {
        let root = temp_workspace("layer");
        write_crate(&root, "app", "nomos-app", "pub struct Driver;\n");
        write_crate(&root, "core", "nomos-core", "pub struct Core;\n");
        let reg = root.join("capabilities.toml");
        std::fs::write(
            &reg,
            r#"
[capabilities.app-driver]
owner = "nomos-app::Driver"
layer = "app"
status = "active"
api_surface = "nomos-app::Driver"
cli_command = "nomos-ctl driver"
consumers = ["nomos-core"]
forbid_redefinition = []
"#,
        )
        .expect("write registry");

        let report = check_with_registry(&root, &reg).expect("check");
        assert_eq!(report.violations.len(), 1);
        assert_eq!(
            report.violations[0].code,
            CapabilityCode::CapabilityLayerViolation
        );
        assert!(
            report.violations[0]
                .to_string()
                .starts_with("FORBIDDEN [capability-layer-violation]")
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn negative_control_unanchored_active_capability() {
        let root = temp_workspace("unanchored");
        write_crate(&root, "core", "nomos-core", "pub struct ClockStamp;\n");
        let reg = root.join("capabilities.toml");
        std::fs::write(
            &reg,
            r#"
[capabilities.clock-stamp]
owner = "nomos-core::ClockStamp"
layer = "core"
status = "active"
api_surface = "nomos-app::capabilities::compare_clock_stamps"
cli_command = "nomos-ctl clock compare"
consumers = []
forbid_redefinition = []
"#,
        )
        .expect("write registry");
        let corpus = root.join("corpus.toml");
        std::fs::write(
            &corpus,
            r#"
[[mutant]]
id = "SM-CLOCK-001"
status = "planned"
"#,
        )
        .expect("write corpus");

        let report = check_with_corpus(&root, &reg, Some(&corpus)).expect("check");
        assert_eq!(report.violations.len(), 1);
        assert_eq!(
            report.violations[0].code,
            CapabilityCode::CapabilityUnanchoredByMutant
        );
        assert!(
            report.violations[0]
                .to_string()
                .starts_with("UNANCHORED [capability-unanchored-by-mutant]")
        );

        std::fs::write(
            &reg,
            r#"
[capabilities.clock-stamp]
owner = "nomos-core::ClockStamp"
layer = "core"
status = "active"
api_surface = "nomos-app::capabilities::compare_clock_stamps"
cli_command = "nomos-ctl clock compare"
consumers = []
forbid_redefinition = []
semantic_mutants = ["SM-CLOCK-001"]
"#,
        )
        .expect("write planned anchor");
        let report_planned = check_with_corpus(&root, &reg, Some(&corpus)).expect("check planned");
        assert_eq!(report_planned.violations.len(), 1);
        assert_eq!(
            report_planned.violations[0].code,
            CapabilityCode::CapabilityUnanchoredByMutant
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn negative_control_missing_api_or_cli_surface() {
        let root = temp_workspace("missing-surface");
        write_crate(&root, "core", "nomos-core", "pub struct ClockStamp;\n");
        let reg = root.join("capabilities.toml");
        std::fs::write(
            &reg,
            r#"
[capabilities.clock-stamp]
owner = "nomos-core::ClockStamp"
layer = "core"
status = "active"
consumers = []
forbid_redefinition = []
"#,
        )
        .expect("write registry");

        let report = check_with_registry(&root, &reg).expect("check");
        assert_eq!(report.violations.len(), 2);
        assert!(
            report
                .violations
                .iter()
                .all(|v| v.code == CapabilityCode::CapabilityMissingSurface)
        );
        assert!(
            report.violations[0]
                .to_string()
                .starts_with("MISSING [capability-missing-surface]")
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
