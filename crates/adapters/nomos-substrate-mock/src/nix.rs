//! Deterministic in-memory [`GenerationControl`] adapter for testing.

use std::collections::BTreeMap;

use nomos_core::nix::generation::{BootspecSummary, GenerationObservation, SwitchAction};
use nomos_core::nix::store_path::StorePathBasename;
use nomos_core::resource::Digest;
use nomos_core::time::ClockStamp;
use nomos_substrate::nix::{GenerationControl, GenerationError};

/// Deterministic in-memory implementation of [`GenerationControl`].
#[derive(Debug, Clone)]
pub struct MockGenerationControl {
    booted_system: Option<StorePathBasename>,
    current_system: Option<StorePathBasename>,
    profiles: BTreeMap<String, (u64, StorePathBasename)>,
    bootspecs: BTreeMap<StorePathBasename, BootspecSummary>,
    now: ClockStamp,
    fail_next_swap: bool,
    fail_next_switch: bool,
    swap_log: Vec<(String, StorePathBasename, u64)>,
    switch_log: Vec<(StorePathBasename, Option<String>, SwitchAction)>,
}

impl MockGenerationControl {
    /// Creates a new [`MockGenerationControl`] at `now`.
    ///
    /// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
    #[must_use]
    pub fn new(now: ClockStamp) -> Self {
        Self {
            booted_system: None,
            current_system: None,
            profiles: BTreeMap::new(),
            bootspecs: BTreeMap::new(),
            now,
            fail_next_swap: false,
            fail_next_switch: false,
            swap_log: Vec::new(),
            switch_log: Vec::new(),
        }
    }

    /// Sets the mock's current [`ClockStamp`].
    pub fn set_now(&mut self, now: ClockStamp) {
        self.now = now;
    }

    /// Advances `CLOCK_BOOTTIME` nanoseconds and wall epoch seconds (simulating active time or suspend).
    pub fn advance_boottime(&mut self, delta_ns: u64) {
        self.now.boottime_ns = self.now.boottime_ns.saturating_add(delta_ns);
        self.now.wall_epoch_secs = self
            .now
            .wall_epoch_secs
            .saturating_add(delta_ns / 1_000_000_000);
    }

    /// Simulates a host reboot with a new `boot_id_hash`.
    pub fn simulate_reboot(&mut self, new_boot_id: Digest, boottime_ns: u64, wall_epoch_secs: u64) {
        self.now = ClockStamp {
            boot_id_hash: new_boot_id,
            boottime_ns,
            wall_epoch_secs,
        };
    }

    /// Sets `/run/booted-system`.
    pub fn set_booted_system(&mut self, toplevel: Option<StorePathBasename>) {
        self.booted_system = toplevel;
    }

    /// Sets `/run/current-system`.
    pub fn set_current_system(&mut self, toplevel: Option<StorePathBasename>) {
        self.current_system = toplevel;
    }

    /// Sets the active generation and store path for `profile_name`.
    pub fn set_profile(
        &mut self,
        profile_name: &str,
        generation: u64,
        toplevel: StorePathBasename,
    ) {
        self.profiles
            .insert(profile_name.to_owned(), (generation, toplevel));
    }

    /// Registers a [`BootspecSummary`] for `toplevel`.
    pub fn register_bootspec(&mut self, summary: BootspecSummary) {
        self.bootspecs.insert(summary.toplevel.clone(), summary);
    }

    /// Causes the next `swap_profile_link` call to fail.
    pub fn fail_next_swap(&mut self) {
        self.fail_next_swap = true;
    }

    /// Causes the next `exec_switch_to_configuration` call to fail.
    pub fn fail_next_switch(&mut self) {
        self.fail_next_switch = true;
    }

    /// Returns recorded profile swaps in call order.
    #[must_use]
    pub fn swap_log(&self) -> &[(String, StorePathBasename, u64)] {
        &self.swap_log
    }

    /// Returns recorded `switch-to-configuration` invocations in call order.
    #[must_use]
    pub fn switch_log(&self) -> &[(StorePathBasename, Option<String>, SwitchAction)] {
        &self.switch_log
    }

    /// Returns the current `/run/current-system` in the mock.
    #[must_use]
    pub fn current_system(&self) -> Option<&StorePathBasename> {
        self.current_system.as_ref()
    }
}

impl GenerationControl for MockGenerationControl {
    fn observe_generation(
        &self,
        profile_name: &str,
    ) -> Result<GenerationObservation, GenerationError> {
        if profile_name.is_empty() || profile_name.contains('/') {
            return Err(GenerationError::InvalidProfile(profile_name.to_owned()));
        }
        let (active_generation, active_toplevel) = match self.profiles.get(profile_name) {
            Some((gen_num, toplevel)) => (Some(*gen_num), Some(toplevel.clone())),
            None => (None, None),
        };
        let bootspec = self
            .current_system
            .as_ref()
            .or(active_toplevel.as_ref())
            .and_then(|t| self.bootspecs.get(t).cloned());
        Ok(GenerationObservation {
            booted_system: self.booted_system.clone(),
            current_system: self.current_system.clone(),
            active_generation,
            active_toplevel,
            bootspec,
            now: self.now,
        })
    }

    fn swap_profile_link(
        &mut self,
        profile_name: &str,
        toplevel: &StorePathBasename,
        generation: u64,
    ) -> Result<(), GenerationError> {
        if profile_name.is_empty() || profile_name.contains('/') {
            return Err(GenerationError::InvalidProfile(profile_name.to_owned()));
        }
        if self.fail_next_swap {
            self.fail_next_swap = false;
            return Err(GenerationError::Io("injected swap failure".into()));
        }
        self.profiles
            .insert(profile_name.to_owned(), (generation, toplevel.clone()));
        self.swap_log
            .push((profile_name.to_owned(), toplevel.clone(), generation));
        Ok(())
    }

    fn exec_switch_to_configuration(
        &mut self,
        toplevel: &StorePathBasename,
        specialisation: Option<&str>,
        action: SwitchAction,
    ) -> Result<(), GenerationError> {
        if self.fail_next_switch {
            self.fail_next_switch = false;
            return Err(GenerationError::SwitchFailed {
                code: Some(1),
                message: "injected switch failure".into(),
            });
        }
        if matches!(action, SwitchAction::Switch | SwitchAction::Test) {
            self.current_system = Some(toplevel.clone());
        }
        self.switch_log
            .push((toplevel.clone(), specialisation.map(str::to_owned), action));
        Ok(())
    }
}
