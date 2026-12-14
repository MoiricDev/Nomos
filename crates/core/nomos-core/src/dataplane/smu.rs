//! Pure binary decoder and range validator for AMD Cezanne SMU `pm_table` clock frames.

use core::fmt;

/// Minimum plausible SMU fabric/memory clock frequency in MHz.
pub const SMU_CLOCK_MIN_MHZ: u32 = 50;

/// Maximum plausible SMU fabric/memory clock frequency in MHz.
pub const SMU_CLOCK_MAX_MHZ: u32 = 4000;

/// Decoded Cezanne SMU clock frequencies rounded to MHz.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SmuClockFrame {
    /// Infinity Fabric clock (`FCLK`) in MHz.
    pub fclk_mhz: u32,
    /// Unified memory controller clock (`UCLK`) in MHz.
    pub uclk_mhz: u32,
    /// DRAM clock (`MCLK`) in MHz.
    pub mclk_mhz: u32,
    /// System-on-Chip clock (`SOCCLK`) in MHz.
    pub socclk_mhz: u32,
}

/// Errors decoding a raw `/sys/kernel/ryzen_smu_drv/pm_table` frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmuClockError {
    /// Raw buffer does not cover all four clock byte offsets.
    TruncatedFrame,
    /// A decoded `f32` clock value is non-finite or outside `[50, 4000]` MHz.
    InvalidClockReading,
}

impl fmt::Display for SmuClockError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TruncatedFrame => f.write_str("SMU pm_table frame is truncated"),
            Self::InvalidClockReading => {
                f.write_str("SMU clock reading is non-finite or out of range")
            }
        }
    }
}

fn read_mhz_f32(frame: &[u8], byte_offset: usize) -> Result<u32, SmuClockError> {
    let end = byte_offset
        .checked_add(4)
        .ok_or(SmuClockError::TruncatedFrame)?;
    let slice = frame
        .get(byte_offset..end)
        .ok_or(SmuClockError::TruncatedFrame)?;
    let bytes: [u8; 4] = [slice[0], slice[1], slice[2], slice[3]];
    let val = f32::from_le_bytes(bytes);
    if !val.is_finite() || val < SMU_CLOCK_MIN_MHZ as f32 || val > SMU_CLOCK_MAX_MHZ as f32 {
        return Err(SmuClockError::InvalidClockReading);
    }
    let rounded = (val + 0.5) as u32;
    Ok(rounded)
}

/// Decodes `[FCLK, UCLK, MCLK, SOCCLK]` from a raw SMU `pm_table` byte frame at `offsets`.
///
/// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
pub fn decode_smu_pm_clocks(
    frame: &[u8],
    offsets: [usize; 4],
) -> Result<SmuClockFrame, SmuClockError> {
    Ok(SmuClockFrame {
        fclk_mhz: read_mhz_f32(frame, offsets[0])?,
        uclk_mhz: read_mhz_f32(frame, offsets[1])?,
        mclk_mhz: read_mhz_f32(frame, offsets[2])?,
        socclk_mhz: read_mhz_f32(frame, offsets[3])?,
    })
}
