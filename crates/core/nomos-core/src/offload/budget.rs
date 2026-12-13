//! K4 integer micro-USD budget gate (`$1.00 = 1_000_000`).
//!
//! All currency values are represented as `u64` micro-USD with `u128`
//! intermediate arithmetic to prevent overflow.

/// Hard monthly credit ceiling (`$40.00`).
pub const HARD_CAP: u64 = 40_000_000;
/// Soft monthly safety gate (`$36.00`), leaving a `$4.00` buffer under [`HARD_CAP`].
pub const SOFT_CAP: u64 = 36_000_000;
/// Daily reference cap (`$1.33`).
pub const DAILY_CAP: u64 = 1_330_000;
/// Default monthly fixed infrastructure overhead (`$9.00`).
pub const DEFAULT_FIXED_OVERHEAD: u64 = 9_000_000;
/// Minimum GCE Spot billing floor in seconds.
pub const GCE_MIN_BILL_SECS: u64 = 60;
/// Worst-case termination jitter added to reservation duration in seconds.
pub const TERMINATION_JITTER_SECS: u64 = 30;
/// Numerator for the 15% Spot rate volatility buffer (`115 / 100`).
pub const RATE_VOLATILITY_NUM: u64 = 115;
/// Denominator for the 15% Spot rate volatility buffer (`115 / 100`).
pub const RATE_VOLATILITY_DEN: u64 = 100;

/// Computes the worst-case reservation duration in seconds, including the
/// 30-second termination jitter and 60-second GCE minimum billing floor.
pub const fn reserve_secs(mins: u32) -> u64 {
    let secs = (mins as u64)
        .saturating_mul(60)
        .saturating_add(TERMINATION_JITTER_SECS);
    if secs < GCE_MIN_BILL_SECS {
        GCE_MIN_BILL_SECS
    } else {
        secs
    }
}

/// Applies the 15% Spot rate volatility buffer using ceiling division in `u128`.
pub const fn buffered_rate_uusd_per_sec(spot_uusd_per_sec: u64) -> u64 {
    let num = (spot_uusd_per_sec as u128) * (RATE_VOLATILITY_NUM as u128)
        + ((RATE_VOLATILITY_DEN as u128) - 1);
    let den = RATE_VOLATILITY_DEN as u128;
    let res = num / den;
    if res > u64::MAX as u128 {
        u64::MAX
    } else {
        res as u64
    }
}

/// Computes the worst-case reservation in micro-USD for `mins` at `spot_uusd_per_sec`.
pub const fn worst_case_reservation_uusd(spot_uusd_per_sec: u64, mins: u32) -> u64 {
    let secs = reserve_secs(mins) as u128;
    let rate = buffered_rate_uusd_per_sec(spot_uusd_per_sec) as u128;
    let total = secs.saturating_mul(rate);
    if total > u64::MAX as u128 {
        u64::MAX
    } else {
        total as u64
    }
}

/// Current monthly and daily spend snapshot supplied to [`evaluate_admission`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BudgetSnapshot {
    /// Fixed monthly infrastructure overhead in micro-USD.
    pub fixed_overhead_uusd: u64,
    /// Spot spend already committed this month in micro-USD.
    pub month_spot_spent_uusd: u64,
    /// Spot budget currently reserved by active jobs this month in micro-USD.
    pub month_reserved_uusd: u64,
    /// Spot spend already committed today in micro-USD.
    pub today_spent_uusd: u64,
    /// Spot budget currently reserved by active jobs today in micro-USD.
    pub today_reserved_uusd: u64,
    /// Count of unresolved jobs in `SuspectUnreaped`.
    pub suspect_unreaped_count: u64,
    /// Count of active offload leases.
    pub active_lease_count: u64,
}

/// Reason a budget admission request was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BudgetRejectReason {
    /// One or more jobs are in `SuspectUnreaped`; gate fails closed.
    SuspectUnreaped,
    /// Request would exceed the `$1.33/day` reference cap.
    DailyCapExceeded,
    /// Request would reach or exceed the `$36.00/month` soft safety gate.
    MonthlySoftCapReached,
    /// Projected month-end spend would reach or exceed the `$40.00/month` hard ceiling.
    MonthlyHardCapProjected,
}

impl BudgetRejectReason {
    /// Returns a stable machine-readable description of the rejection reason.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SuspectUnreaped => "fail-closed: unresolved SuspectUnreaped job exists",
            Self::DailyCapExceeded => "exceeds $1.33/day reference cap",
            Self::MonthlySoftCapReached => "reaches $36.00/mo soft safety gate",
            Self::MonthlyHardCapProjected => {
                "projected month-end trajectory hits $40.00/mo ceiling"
            }
        }
    }
}

/// Outcome of [`evaluate_admission`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BudgetDecision {
    /// Request is admitted with the computed reservation and headroom.
    Admit {
        /// Worst-case reservation in micro-USD.
        worst_case_uusd: u64,
        /// Projected month-end total spend in micro-USD.
        projected_month_end_uusd: u64,
        /// Remaining headroom below [`SOFT_CAP`] in micro-USD.
        remaining_soft_headroom_uusd: u64,
    },
    /// Request is rejected for the given reason.
    Reject(BudgetRejectReason),
}

/// Evaluates whether a Spot offload request with `worst_case_uusd` may be admitted
/// on `day_of_month` (`1..=31`).
pub fn evaluate_admission(
    snap: &BudgetSnapshot,
    worst_case_uusd: u64,
    day_of_month: u32,
) -> BudgetDecision {
    if snap.suspect_unreaped_count > 0 {
        return BudgetDecision::Reject(BudgetRejectReason::SuspectUnreaped);
    }

    let today_total = snap
        .today_spent_uusd
        .saturating_add(snap.today_reserved_uusd)
        .saturating_add(worst_case_uusd);
    if today_total > DAILY_CAP {
        return BudgetDecision::Reject(BudgetRejectReason::DailyCapExceeded);
    }

    let month_spot_committed = snap
        .month_spot_spent_uusd
        .saturating_add(snap.month_reserved_uusd)
        .saturating_add(worst_case_uusd);
    let total_committed = snap
        .fixed_overhead_uusd
        .saturating_add(month_spot_committed);
    if total_committed >= SOFT_CAP {
        return BudgetDecision::Reject(BudgetRejectReason::MonthlySoftCapReached);
    }

    let smooth_day = day_of_month.clamp(1, 31).max(3);
    let projected_spot = ((u128::from(month_spot_committed) * 30) / u128::from(smooth_day))
        .min(u128::from(u64::MAX)) as u64;
    let projected_total = snap.fixed_overhead_uusd.saturating_add(projected_spot);
    if projected_total >= HARD_CAP {
        return BudgetDecision::Reject(BudgetRejectReason::MonthlyHardCapProjected);
    }

    let remaining_soft = SOFT_CAP.saturating_sub(total_committed);
    BudgetDecision::Admit {
        worst_case_uusd,
        projected_month_end_uusd: projected_total,
        remaining_soft_headroom_uusd: remaining_soft,
    }
}
