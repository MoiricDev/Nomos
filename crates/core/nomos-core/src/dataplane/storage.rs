//! Storage-boundary Assessment and `FS_IOC_FIEMAP` to NVMe namespace LBA translation.

use core::fmt;

/// Linux `statfs.f_type` magic for Ext4 (`EXT4_SUPER_MAGIC`).
pub const EXT4_SUPER_MAGIC: u64 = 0xEF53;

/// Linux `statfs.f_type` magic for XFS (`XFS_SB_MAGIC`).
pub const XFS_SB_MAGIC: u64 = 0x5846_5342;

/// Linux `statfs.f_type` magic for Btrfs (`BTRFS_SUPER_MAGIC`).
pub const BTRFS_SUPER_MAGIC: u64 = 0x9123_683E;

/// Linux `statfs.f_type` magic for tmpfs (`TMPFS_MAGIC`).
pub const TMPFS_MAGIC: u64 = 0x0102_1994;

/// `FIEMAP_EXTENT_UNKNOWN`: extent location is unknown.
pub const FIEMAP_EXTENT_UNKNOWN: u32 = 0x0000_0002;

/// `FIEMAP_EXTENT_DELALLOC`: delayed allocation without physical LBA assignment.
pub const FIEMAP_EXTENT_DELALLOC: u32 = 0x0000_0004;

/// `FIEMAP_EXTENT_ENCODED`: encrypted or compressed extent unreadable raw.
pub const FIEMAP_EXTENT_ENCODED: u32 = 0x0000_0008;

/// `FIEMAP_EXTENT_NOT_ALIGNED`: extent does not start on filesystem block boundary.
pub const FIEMAP_EXTENT_NOT_ALIGNED: u32 = 0x0000_0100;

/// `FIEMAP_EXTENT_UNWRITTEN`: preallocated unwritten extent.
pub const FIEMAP_EXTENT_UNWRITTEN: u32 = 0x0000_0800;

/// `FIEMAP_EXTENT_SHARED`: shared/reflinked CoW extent.
pub const FIEMAP_EXTENT_SHARED: u32 = 0x0000_2000;

const FORBIDDEN_FIEMAP_FLAGS: u32 = FIEMAP_EXTENT_UNKNOWN
    | FIEMAP_EXTENT_DELALLOC
    | FIEMAP_EXTENT_ENCODED
    | FIEMAP_EXTENT_NOT_ALIGNED
    | FIEMAP_EXTENT_UNWRITTEN
    | FIEMAP_EXTENT_SHARED;

const DIRECT_IO_ALIGN_BYTES: u64 = 4096;

/// Role of a storage mount point in an accelerator host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataplaneStorageRole {
    /// OS root (`/`) and `/nix/store`: Btrfs compression/scrubs or Ext4 are valid.
    ControlPlaneOs,
    /// Read-only `O_DIRECT` + `io_uring` checkpoint streaming.
    DirectWeightStream,
    /// Random in-place KV-cache spill writes (`fallocate`).
    KvCacheSpillSlab,
    /// Raw NVMe namespace passthrough using `FS_IOC_FIEMAP` physical LBAs.
    RawNamespaceFiemap,
}

/// Reason a filesystem violates the dataplane boundary contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataplaneFsVariance {
    /// Default CoW Btrfs runs data checksums on worker threads and relocates LBAs.
    CowChecksumsAndLbaDrift,
    /// `nodatacow` (`chattr +C`) Btrfs can still split extents on snapshot (`cow-once`).
    NoDataCowSnapshotCowOnce,
    /// Memory-backed or unrecognized filesystem unsuitable for NVMe direct I/O.
    UnsupportedFilesystemMagic(u64),
}

/// Pure Assessment of a filesystem for a storage role (ADR 0034).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataplaneFsAssessment {
    /// Filesystem satisfies the boundary contract.
    Satisfied,
    /// Filesystem violates the boundary contract.
    Variance(DataplaneFsVariance),
    /// Filesystem magic could not be observed (`0`); never implies Variance.
    Indeterminate,
}

impl DataplaneFsAssessment {
    /// Whether the Assessment is a `Variance`.
    ///
    /// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
    #[must_use]
    pub const fn is_variance(self) -> bool {
        matches!(self, Self::Variance(_))
    }
}

/// Assesses whether an observed `statfs.f_type` filesystem magic satisfies `role`.
///
/// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
#[must_use]
pub const fn assess_dataplane_fs(
    fs_magic: u64,
    has_nocow: bool,
    role: DataplaneStorageRole,
) -> DataplaneFsAssessment {
    if fs_magic == 0 {
        return DataplaneFsAssessment::Indeterminate;
    }
    match (role, fs_magic, has_nocow) {
        (
            DataplaneStorageRole::ControlPlaneOs,
            EXT4_SUPER_MAGIC | XFS_SB_MAGIC | BTRFS_SUPER_MAGIC,
            _,
        ) => DataplaneFsAssessment::Satisfied,
        (_, EXT4_SUPER_MAGIC | XFS_SB_MAGIC, _) => DataplaneFsAssessment::Satisfied,
        (_, BTRFS_SUPER_MAGIC, true) => {
            DataplaneFsAssessment::Variance(DataplaneFsVariance::NoDataCowSnapshotCowOnce)
        }
        (_, BTRFS_SUPER_MAGIC, false) => {
            DataplaneFsAssessment::Variance(DataplaneFsVariance::CowChecksumsAndLbaDrift)
        }
        (_, other, _) => {
            DataplaneFsAssessment::Variance(DataplaneFsVariance::UnsupportedFilesystemMagic(other))
        }
    }
}

/// One `FS_IOC_FIEMAP` extent descriptor from Linux.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FiemapExtentInput {
    /// Logical byte offset inside the file.
    pub fe_logical: u64,
    /// Physical byte offset relative to the start of the backing block device/partition.
    pub fe_physical: u64,
    /// Byte length of the extent.
    pub length: u64,
    /// Raw `FIEMAP_EXTENT_*` bitmask.
    pub flags: u32,
}

/// Translated physical span in NVMe namespace LBA coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NamespaceLbaSpan {
    /// Absolute starting LBA relative to namespace LBA 0.
    pub start_lba: u64,
    /// Number of logical sectors covered by this span.
    pub sector_count: u64,
    /// Byte length of this span.
    pub byte_len: u64,
}

/// Rejection reasons for `FS_IOC_FIEMAP` to namespace LBA translation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FiemapError {
    /// Sector size is zero, not a power of two, or exceeds 4096 bytes.
    InvalidSectorSize,
    /// Extent has zero byte length.
    ZeroLengthExtent,
    /// Extent carries disallowed dirty, encoded, shared, or unaligned flags.
    UnsupportedExtentFlags(u32),
    /// Physical offset or length is not 4096-byte aligned for `O_DIRECT`.
    UnalignedDirectIo,
    /// Partition offset plus extent offset overflowed `u64`.
    Overflow,
}

impl fmt::Display for FiemapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidSectorSize => f.write_str("invalid NVMe logical sector size"),
            Self::ZeroLengthExtent => f.write_str("FIEMAP extent has zero length"),
            Self::UnsupportedExtentFlags(flags) => {
                write!(f, "unsupported FIEMAP extent flags: {flags:#x}")
            }
            Self::UnalignedDirectIo => f.write_str("FIEMAP extent is not 4096-byte aligned"),
            Self::Overflow => f.write_str("FIEMAP LBA arithmetic overflow"),
        }
    }
}

/// Translates a partition-relative `FS_IOC_FIEMAP` extent into absolute namespace LBAs.
///
/// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
pub fn translate_fiemap_extent(
    part_start_sectors: u64,
    sector_bytes: u64,
    extent: FiemapExtentInput,
) -> Result<NamespaceLbaSpan, FiemapError> {
    if sector_bytes == 0 || !sector_bytes.is_power_of_two() || sector_bytes > DIRECT_IO_ALIGN_BYTES
    {
        return Err(FiemapError::InvalidSectorSize);
    }
    if extent.length == 0 {
        return Err(FiemapError::ZeroLengthExtent);
    }
    let bad_flags = extent.flags & FORBIDDEN_FIEMAP_FLAGS;
    if bad_flags != 0 {
        return Err(FiemapError::UnsupportedExtentFlags(bad_flags));
    }
    if !extent.fe_physical.is_multiple_of(DIRECT_IO_ALIGN_BYTES)
        || !extent.length.is_multiple_of(DIRECT_IO_ALIGN_BYTES)
    {
        return Err(FiemapError::UnalignedDirectIo);
    }
    let rel_sectors = extent.fe_physical / sector_bytes;
    let start_lba = part_start_sectors
        .checked_add(rel_sectors)
        .ok_or(FiemapError::Overflow)?;
    let sector_count = extent.length / sector_bytes;
    let _end = start_lba
        .checked_add(sector_count)
        .ok_or(FiemapError::Overflow)?;
    Ok(NamespaceLbaSpan {
        start_lba,
        sector_count,
        byte_len: extent.length,
    })
}
