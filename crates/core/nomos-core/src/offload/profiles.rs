//! Compiled Spot hardware profile table and hardware-to-disk compatibility matrix.

/// Network addressing mode for an offload worker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetworkMode {
    /// Pure IPv6 networking (required).
    Ipv6Only,
    /// Dual-stack IPv4/IPv6 (rejected).
    DualStack,
    /// IPv4-only networking (rejected).
    Ipv4Only,
}

/// Guest OS image family for an offload worker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFamily {
    /// Debian Linux (supported).
    Debian,
    /// Ubuntu Linux (supported).
    Ubuntu,
    /// Any other image family (rejected).
    Other,
}

/// Boot/scratch disk type requested for an offload worker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiskType {
    /// Standard persistent balanced disk (`pd-balanced`).
    PdBalanced,
    /// Hyperdisk Balanced (required for `C4*` and `N4*` families).
    HyperdiskBalanced,
    /// Local NVMe scratch disk (only valid on `-lssd` profiles).
    LocalNvme,
}

/// Static specification of an approved Spot machine profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProfileSpec {
    /// GCE machine type identifier.
    pub machine_type: &'static str,
    /// Virtual CPU count.
    pub vcpus: u32,
    /// Memory in GiB.
    pub ram_gib: u32,
    /// Nominal Spot price in micro-USD per second.
    pub spot_uusd_per_sec: u64,
    /// Whether the profile supports Local NVMe (`-lssd`).
    pub supports_lssd: bool,
    /// Whether the profile requires Hyperdisk Balanced instead of `pd-balanced`.
    pub requires_hyperdisk: bool,
    /// Default runtime cap in minutes.
    pub default_mins: u32,
    /// Hard maximum runtime cap in minutes.
    pub hard_cap_mins: u32,
}

/// Compiled table of the 8 approved Spot profiles.
pub const PROFILES: [ProfileSpec; 8] = [
    ProfileSpec {
        machine_type: "c3d-highmem-8-lssd",
        vcpus: 8,
        ram_gib: 64,
        spot_uusd_per_sec: 40,
        supports_lssd: true,
        requires_hyperdisk: false,
        default_mins: 60,
        hard_cap_mins: 180,
    },
    ProfileSpec {
        machine_type: "c3d-standard-16-lssd",
        vcpus: 16,
        ram_gib: 64,
        spot_uusd_per_sec: 56,
        supports_lssd: true,
        requires_hyperdisk: false,
        default_mins: 120,
        hard_cap_mins: 180,
    },
    ProfileSpec {
        machine_type: "c3-highmem-8",
        vcpus: 8,
        ram_gib: 64,
        spot_uusd_per_sec: 52,
        supports_lssd: false,
        requires_hyperdisk: false,
        default_mins: 60,
        hard_cap_mins: 180,
    },
    ProfileSpec {
        machine_type: "c3-highcpu-22",
        vcpus: 22,
        ram_gib: 44,
        spot_uusd_per_sec: 92,
        supports_lssd: false,
        requires_hyperdisk: false,
        default_mins: 120,
        hard_cap_mins: 180,
    },
    ProfileSpec {
        machine_type: "c3d-standard-30-lssd",
        vcpus: 30,
        ram_gib: 120,
        spot_uusd_per_sec: 105,
        supports_lssd: true,
        requires_hyperdisk: false,
        default_mins: 120,
        hard_cap_mins: 180,
    },
    ProfileSpec {
        machine_type: "c3d-highcpu-60",
        vcpus: 60,
        ram_gib: 120,
        spot_uusd_per_sec: 150,
        supports_lssd: false,
        requires_hyperdisk: false,
        default_mins: 120,
        hard_cap_mins: 180,
    },
    ProfileSpec {
        machine_type: "c4d-highcpu-32",
        vcpus: 32,
        ram_gib: 64,
        spot_uusd_per_sec: 157,
        supports_lssd: false,
        requires_hyperdisk: true,
        default_mins: 120,
        hard_cap_mins: 180,
    },
    ProfileSpec {
        machine_type: "c2d-highcpu-32",
        vcpus: 32,
        ram_gib: 64,
        spot_uusd_per_sec: 160,
        supports_lssd: false,
        requires_hyperdisk: false,
        default_mins: 120,
        hard_cap_mins: 180,
    },
];

/// Requested worker launch specification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkerSpec<'a> {
    /// Requested GCE machine type.
    pub machine_type: &'a str,
    /// Requested network addressing mode.
    pub network_mode: NetworkMode,
    /// Requested guest OS image family.
    pub image_family: ImageFamily,
    /// Requested disk type.
    pub disk_type: DiskType,
}

/// Validation failure returned by [`validate_worker_spec`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpecError {
    /// `machine_type` is not in [`PROFILES`].
    UnknownProfile,
    /// `network_mode` is not [`NetworkMode::Ipv6Only`].
    NetworkNotIpv6Only,
    /// `image_family` is neither Debian nor Ubuntu.
    UnsupportedImageFamily,
    /// `C4*` or `N4*` machine family cannot use `PdBalanced`; requires `HyperdiskBalanced`.
    HyperdiskRequiredForGeneration,
    /// `LocalNvme` requested on a profile without `-lssd` support.
    LocalNvmeUnsupported,
}

/// Looks up a compiled [`ProfileSpec`] by `machine_type`.
pub fn lookup_profile(machine_type: &str) -> Option<&'static ProfileSpec> {
    PROFILES
        .iter()
        .find(|profile| profile.machine_type == machine_type)
}

/// Validates `spec` against networking, image family, and hardware-to-disk
/// compatibility invariants.
pub fn validate_worker_spec(spec: &WorkerSpec<'_>) -> Result<&'static ProfileSpec, SpecError> {
    let profile = lookup_profile(spec.machine_type).ok_or(SpecError::UnknownProfile)?;

    if spec.network_mode != NetworkMode::Ipv6Only {
        return Err(SpecError::NetworkNotIpv6Only);
    }

    if !matches!(spec.image_family, ImageFamily::Debian | ImageFamily::Ubuntu) {
        return Err(SpecError::UnsupportedImageFamily);
    }

    let is_gen4 = spec.machine_type.starts_with("c4") || spec.machine_type.starts_with("n4");
    if (is_gen4 || profile.requires_hyperdisk) && spec.disk_type == DiskType::PdBalanced {
        return Err(SpecError::HyperdiskRequiredForGeneration);
    }

    if spec.disk_type == DiskType::LocalNvme
        && (!spec.machine_type.ends_with("-lssd") || !profile.supports_lssd)
    {
        return Err(SpecError::LocalNvmeUnsupported);
    }

    Ok(profile)
}
