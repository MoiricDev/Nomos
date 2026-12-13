//! Linux NixOS generation control adapter (`org.nixos.bootspec.v1`, atomic symlink swap,
//! direct `switch-to-configuration` execution without shell).

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Command;

use nomos_core::nix::generation::{BootspecSummary, GenerationObservation, SwitchAction};
use nomos_core::nix::store_path::{StorePathBasename, parse_store_path};
use nomos_substrate::nix::{GenerationControl, GenerationError};
use serde::Deserialize;

use crate::boot_clock::current_clock_stamp;

/// Linux implementation of [`GenerationControl`] rooted at `/` (or a custom root for testing).
#[derive(Debug, Clone)]
pub struct LinuxGenerationControl {
    root: PathBuf,
}

impl Default for LinuxGenerationControl {
    fn default() -> Self {
        Self::new()
    }
}

impl LinuxGenerationControl {
    /// Creates a [`LinuxGenerationControl`] rooted at `/`.
    ///
    /// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
    #[must_use]
    pub fn new() -> Self {
        Self {
            root: PathBuf::from("/"),
        }
    }

    /// Creates a [`LinuxGenerationControl`] rooted at `root` (for isolated testing).
    ///
    /// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
    #[must_use]
    pub fn with_root(root: PathBuf) -> Self {
        Self { root }
    }

    fn path_under_root(&self, abs_path: &str) -> PathBuf {
        let rel = abs_path.trim_start_matches('/');
        self.root.join(rel)
    }

    fn read_system_link(
        &self,
        abs_path: &str,
    ) -> Result<Option<StorePathBasename>, GenerationError> {
        let link_path = self.path_under_root(abs_path);
        match fs::read_link(&link_path) {
            Ok(target) => {
                let text = target.to_string_lossy();
                let parsed = parse_store_path(&text).map_err(|err| {
                    GenerationError::Parse(format!("invalid store path at `{abs_path}`: {err}"))
                })?;
                Ok(Some(parsed))
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(GenerationError::Io(format!(
                "readlink `{}`: {err}",
                link_path.display()
            ))),
        }
    }

    fn read_profile_link(
        &self,
        profile_name: &str,
    ) -> Result<(Option<u64>, Option<StorePathBasename>), GenerationError> {
        validate_profile_name(profile_name)?;
        let profiles_dir = self.path_under_root("nix/var/nix/profiles");
        let profile_link = profiles_dir.join(profile_name);
        let target = match fs::read_link(&profile_link) {
            Ok(t) => t,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok((None, None)),
            Err(err) => {
                return Err(GenerationError::Io(format!(
                    "readlink `{}`: {err}",
                    profile_link.display()
                )));
            }
        };
        let target_str = target.to_string_lossy();
        if let Ok(direct) = parse_store_path(&target_str) {
            return Ok((None, Some(direct)));
        }

        let link_name = target
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| GenerationError::Parse("profile symlink has non-UTF-8 target".into()))?;
        let gen_num = parse_generation_from_link_name(profile_name, link_name);
        let gen_link_path = if target.is_absolute() {
            self.path_under_root(&target_str)
        } else {
            profiles_dir.join(&target)
        };
        match fs::read_link(&gen_link_path) {
            Ok(store_target) => {
                let parsed = parse_store_path(&store_target.to_string_lossy()).map_err(|err| {
                    GenerationError::Parse(format!(
                        "invalid store path at `{}`: {err}",
                        gen_link_path.display()
                    ))
                })?;
                Ok((gen_num, Some(parsed)))
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok((gen_num, None)),
            Err(err) => Err(GenerationError::Io(format!(
                "readlink `{}`: {err}",
                gen_link_path.display()
            ))),
        }
    }

    fn read_bootspec(
        &self,
        toplevel: &StorePathBasename,
    ) -> Result<Option<BootspecSummary>, GenerationError> {
        let boot_json_path = self
            .path_under_root(&toplevel.canonical_path())
            .join("boot.json");
        match fs::read_to_string(&boot_json_path) {
            Ok(raw) => parse_bootspec_v1(&raw).map(Some),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(GenerationError::Io(format!(
                "read `{}`: {err}",
                boot_json_path.display()
            ))),
        }
    }
}

impl GenerationControl for LinuxGenerationControl {
    fn observe_generation(
        &self,
        profile_name: &str,
    ) -> Result<GenerationObservation, GenerationError> {
        let booted_system = self.read_system_link("/run/booted-system")?;
        let current_system = self.read_system_link("/run/current-system")?;
        let (active_generation, active_toplevel) = self.read_profile_link(profile_name)?;

        let bootspec_source = current_system.as_ref().or(active_toplevel.as_ref());
        let bootspec = match bootspec_source {
            Some(toplevel) => self.read_bootspec(toplevel)?,
            None => None,
        };

        Ok(GenerationObservation {
            booted_system,
            current_system,
            active_generation,
            active_toplevel,
            bootspec,
            now: current_clock_stamp(0),
        })
    }

    fn swap_profile_link(
        &mut self,
        profile_name: &str,
        toplevel: &StorePathBasename,
        generation: u64,
    ) -> Result<(), GenerationError> {
        validate_profile_name(profile_name)?;
        let profiles_dir = self.path_under_root("nix/var/nix/profiles");
        fs::create_dir_all(&profiles_dir).map_err(|err| {
            GenerationError::Io(format!(
                "create profiles dir `{}`: {err}",
                profiles_dir.display()
            ))
        })?;

        let gen_link_name = format!("{profile_name}-{generation}-link");
        let gen_link_path = profiles_dir.join(&gen_link_name);
        let canonical_store = toplevel.canonical_path();
        atomic_symlink(&canonical_store, &gen_link_path)?;

        let profile_path = profiles_dir.join(profile_name);
        atomic_symlink(&gen_link_name, &profile_path)?;
        Ok(())
    }

    fn exec_switch_to_configuration(
        &mut self,
        toplevel: &StorePathBasename,
        specialisation: Option<&str>,
        action: SwitchAction,
    ) -> Result<(), GenerationError> {
        let mut bin_path = self.path_under_root(&toplevel.canonical_path());
        if let Some(spec) = specialisation {
            if spec.is_empty() || spec.contains('/') || spec.contains('\0') || spec == ".." {
                return Err(GenerationError::InvalidProfile(format!(
                    "invalid specialisation `{spec}`"
                )));
            }
            bin_path = bin_path.join("specialisation").join(spec);
        }
        bin_path = bin_path.join("bin").join("switch-to-configuration");

        let output = Command::new(&bin_path)
            .arg(action.as_str())
            .output()
            .map_err(|err| GenerationError::SwitchFailed {
                code: None,
                message: format!("spawn `{}`: {err}", bin_path.display()),
            })?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
            return Err(GenerationError::SwitchFailed {
                code: output.status.code(),
                message: if stderr.is_empty() {
                    format!("`{}` exited with failure", bin_path.display())
                } else {
                    stderr
                },
            });
        }
        Ok(())
    }
}

#[derive(Debug, Deserialize)]
struct RawBootJson {
    #[serde(rename = "org.nixos.bootspec.v1")]
    bootspec_v1: Option<RawBootspecV1>,
    #[serde(rename = "org.nixos.specialisation.v1", default)]
    specialisation_v1: BTreeMap<String, serde_json::Value>,
}

#[derive(Debug, Deserialize)]
struct RawBootspecV1 {
    toplevel: String,
    label: String,
    #[serde(default)]
    kernel: Option<String>,
    #[serde(default)]
    init: Option<String>,
}

/// Parses an `org.nixos.bootspec.v1` `boot.json` payload into a [`BootspecSummary`].
///
/// Complexity: $O(n + s \log s)$ time, $O(n + s)$ auxiliary space, where $n$ is
/// `raw.len()` and $s$ is the number of specialisations.
pub fn parse_bootspec_v1(raw: &str) -> Result<BootspecSummary, GenerationError> {
    let parsed: RawBootJson = serde_json::from_str(raw)
        .map_err(|err| GenerationError::Parse(format!("invalid boot.json: {err}")))?;
    let v1 = parsed.bootspec_v1.ok_or_else(|| {
        GenerationError::Parse("boot.json missing `org.nixos.bootspec.v1`".into())
    })?;
    let toplevel = parse_store_path(&v1.toplevel).map_err(|err| {
        GenerationError::Parse(format!(
            "invalid bootspec toplevel `{}`: {err}",
            v1.toplevel
        ))
    })?;
    let specialisations: Vec<String> = parsed.specialisation_v1.into_keys().collect();
    Ok(BootspecSummary {
        toplevel,
        label: v1.label,
        kernel: v1.kernel,
        init: v1.init,
        specialisations,
    })
}

fn validate_profile_name(profile_name: &str) -> Result<(), GenerationError> {
    if profile_name.is_empty()
        || profile_name == "."
        || profile_name == ".."
        || profile_name.contains('/')
        || profile_name.contains('\0')
        || !profile_name.bytes().all(|b| b.is_ascii_graphic())
    {
        return Err(GenerationError::InvalidProfile(profile_name.to_owned()));
    }
    Ok(())
}

fn parse_generation_from_link_name(profile_name: &str, link_name: &str) -> Option<u64> {
    let prefix = format!("{profile_name}-");
    let rest = link_name.strip_prefix(&prefix)?;
    let num_str = rest.strip_suffix("-link")?;
    num_str.parse::<u64>().ok()
}

fn atomic_symlink(target: &str, dest: &Path) -> Result<(), GenerationError> {
    let parent = dest.parent().ok_or_else(|| {
        GenerationError::Io(format!("symlink `{}` has no parent dir", dest.display()))
    })?;
    let file_name = dest
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| GenerationError::Io(format!("invalid symlink path `{}`", dest.display())))?;
    let tmp_path = parent.join(format!(".{file_name}.tmp.{}", std::process::id()));
    let _ = fs::remove_file(&tmp_path);
    symlink(target, &tmp_path).map_err(|err| {
        GenerationError::Io(format!(
            "create temp symlink `{}` -> `{target}`: {err}",
            tmp_path.display()
        ))
    })?;
    if let Err(err) = fs::rename(&tmp_path, dest) {
        let _ = fs::remove_file(&tmp_path);
        return Err(GenerationError::Io(format!(
            "rename `{}` -> `{}`: {err}",
            tmp_path.display(),
            dest.display()
        )));
    }
    Ok(())
}
