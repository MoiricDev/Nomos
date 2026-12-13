{ pkgs }:
let
  sysctl = import ./sysctl.nix;
  storage = import ./storage.nix;
  daemons = import ./daemons.nix;
  lib = pkgs.lib;

  managedFiles = [
    "etc/sysctl.d/90-workstation-hygiene.conf"
    "etc/sysctl.d/91-inotify.conf"
    "etc/udev/rules.d/60-nvme-readahead.rules"
    "etc/tmpfiles.d/thp-shmem.conf"
    "etc/systemd/system/nix-daemon.service.d/workstation.conf"
  ];

  rustStr = s: builtins.toJSON s;
  rustSlice = items:
    if items == [ ] then "&[]"
    else "&[\n" + lib.concatMapStrings (x: "    ${rustStr x},\n") items + "]";

  generatedRustSpec = ''
    //! AUTO-GENERATED FROM `system/{sysctl,storage,daemons}.nix` — DO NOT EDIT BY HAND.
    //! Enforced byte-identical by `nix flake check` (`spec-parity`).
    //! Zero heap allocations; all invariant tables live in `.rodata`.

    pub const SYSCTL_INVARIANTS: &[(&str, &str)] = &[
    ${lib.concatMapStrings (e: "    (${rustStr e.key}, ${rustStr e.value}),\n") sysctl.invariants}];

    pub const EXPECTED_READ_AHEAD_KB: &str = ${rustStr storage.online.readAheadKb};
    pub const EXPECTED_THP_SHMEM: &str = ${rustStr storage.online.thpShmem};
    pub const EXPECTED_TUNED_PROFILE: &str = ${rustStr daemons.online.tunedProfile};
    pub const EXPECTED_APP_SLICE_MEM_HIGH: &str = ${rustStr daemons.online.appSliceMemoryHigh};
    pub const EXPECTED_RCLONE_SERVICE: &str = ${rustStr daemons.online.rcloneUserService};

    pub const ENABLED_SYSTEM_UNITS: &[&str] = ${rustSlice daemons.online.enabledUnits};

    pub const DISABLED_SYSTEM_UNITS: &[&str] = ${rustSlice daemons.online.disabledUnits};

    pub const NIX_DAEMON_DROPIN_PATH: &str = ${rustStr daemons.nixDaemonDropInPath};
    pub const NIX_DAEMON_DROPIN_CONTENT: &str = ${rustStr daemons.nixDaemonDropIn};

    pub const MANAGED_SYSTEM_FILES: &[&str] = ${rustSlice managedFiles};

    // Reboot/maintenance-deferred invariants (evaluated only under `verify --all`)
    pub const DEFERRED_FSTAB_NOATIME_MOUNTS: &[&str] = ${rustSlice storage.deferred.fstabNoAtimeMounts};
    pub const DEFERRED_DATA_MOUNT: &str = ${rustStr storage.deferred.dataMount};
    pub const DEFERRED_DATA_FSTYPE: &str = ${rustStr storage.deferred.dataTargetFstype};
    pub const DEFERRED_DATA_BLOCK_DEV: &str = ${rustStr storage.deferred.dataBlockDevice};
    pub const DEFERRED_DATA_SECTOR_BYTES: &str = ${rustStr storage.deferred.dataTargetSectorBytes};
    pub const DEFERRED_FEDORA_VERSION: &str = ${rustStr daemons.deferred.fedoraVersion};
    pub const DEFERRED_MIN_KERNEL: &str = ${rustStr daemons.deferred.minKernelVersion};
  '';

  manifest = {
    schemaVersion = 2;
    host = "fedora-blade";
    hardware = "Razer Blade 15 Base (RZ09-0369)";
    posture = "stationary-ac-workstation";
    online = {
      sysctl = builtins.listToAttrs (map (e: { name = e.key; value = e.value; }) sysctl.invariants);
      storage = storage.online;
      daemons = daemons.online;
    };
    deferred = {
      storage = storage.deferred;
      os = daemons.deferred;
    };
    managedSystemFiles = managedFiles;
  };
in
pkgs.runCommand "blade-linux-workstation-system-bundle" { } ''
  mkdir -p \
    "$out/etc/sysctl.d" \
    "$out/etc/udev/rules.d" \
    "$out/etc/tmpfiles.d" \
    "$out/etc/systemd/system/nix-daemon.service.d" \
    "$out/share/blade-linux-workstation"

  cat > "$out/etc/sysctl.d/90-workstation-hygiene.conf" <<'EOF'
${sysctl.workstationHygiene}EOF

  cat > "$out/etc/sysctl.d/91-inotify.conf" <<'EOF'
${sysctl.inotify}EOF

  cat > "$out/etc/udev/rules.d/60-nvme-readahead.rules" <<'EOF'
${storage.nvmeReadaheadUdev}EOF

  cat > "$out/etc/tmpfiles.d/thp-shmem.conf" <<'EOF'
${storage.thpShmemTmpfiles}EOF

  cat > "$out/etc/systemd/system/nix-daemon.service.d/workstation.conf" <<'EOF'
${daemons.nixDaemonDropIn}EOF

  cat > "$out/share/blade-linux-workstation/nix-conf-delta.txt" <<'EOF'
${daemons.nixConfNotes}EOF

  cat > "$out/share/blade-linux-workstation/generated_spec.rs" <<'EOF'
${generatedRustSpec}EOF

  cat > "$out/share/blade-linux-workstation/manifest.json" <<'EOF'
${builtins.toJSON manifest}
EOF
''
