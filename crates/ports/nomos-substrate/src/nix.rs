//! Single-operation NixOS generation control port.
//!
//! Uses only domain types from `nomos_core::nix` (`serde`-free, `std::io`-free).

use alloc::string::String;
use core::fmt;

use nomos_core::nix::generation::{GenerationObservation, SwitchAction};
use nomos_core::nix::store_path::StorePathBasename;

/// Errors returned by [`GenerationControl`] adapters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GenerationError {
    /// Filesystem or symlink read/write failure at the OS boundary.
    Io(String),
    /// Invalid store path, generation number, or `boot.json` payload.
    Parse(String),
    /// Profile name is empty or contains invalid path characters.
    InvalidProfile(String),
    /// `switch-to-configuration` exited with a non-zero status or could not be spawned.
    SwitchFailed {
        /// Exit status code if the process terminated normally.
        code: Option<i32>,
        /// Diagnostic message.
        message: String,
    },
}

impl fmt::Display for GenerationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(msg) => write!(f, "generation I/O error: {msg}"),
            Self::Parse(msg) => write!(f, "generation parse error: {msg}"),
            Self::InvalidProfile(msg) => write!(f, "invalid profile name: {msg}"),
            Self::SwitchFailed { code, message } => match code {
                Some(c) => write!(f, "switch-to-configuration failed (exit {c}): {message}"),
                None => write!(f, "switch-to-configuration failed: {message}"),
            },
        }
    }
}

impl core::error::Error for GenerationError {}

/// Single-operation port for observing NixOS generations, swapping profile symlinks,
/// and invoking `switch-to-configuration`.
pub trait GenerationControl {
    /// Observes `/run/booted-system`, `/run/current-system`, the active profile generation,
    /// and `org.nixos.bootspec.v1` metadata.
    ///
    /// Complexity: one I/O pass + $O(n + s)$ time and auxiliary space, where $n$ is
    /// `boot.json` byte length and $s$ is the number of specialisations.
    fn observe_generation(
        &self,
        profile_name: &str,
    ) -> Result<GenerationObservation, GenerationError>;

    /// Atomically updates the profile symlink for `profile_name` to point to `toplevel`
    /// at `generation`.
    ///
    /// Complexity: one symlink + rename operation, $O(n)$ auxiliary space where $n$ is path length.
    fn swap_profile_link(
        &mut self,
        profile_name: &str,
        toplevel: &StorePathBasename,
        generation: u64,
    ) -> Result<(), GenerationError>;

    /// Executes `<toplevel>/bin/switch-to-configuration` directly with `action`
    /// (and optional `specialisation`), without shell execution.
    ///
    /// Complexity: one process execution, $O(1)$ auxiliary space.
    fn exec_switch_to_configuration(
        &mut self,
        toplevel: &StorePathBasename,
        specialisation: Option<&str>,
        action: SwitchAction,
    ) -> Result<(), GenerationError>;
}
