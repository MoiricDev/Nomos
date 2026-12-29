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

/// Default single-runtime concurrency ceiling (`N_max = 1`) for ephemeral Colab leases.
pub const COLAB_CU_MAX_ACTIVE_SLOTS: u32 = 1;
/// Mandatory Colab Compute Unit reserve floor in milliccu (`50.000 CU = 50_000 milliccu`).
pub const COLAB_CU_RESERVE_FLOOR_MILLICCU: u64 = 50_000;
/// Cumulative Colab Compute Unit program cap in milliccu (`1,000.000 CU = 1_000_000 milliccu`).
pub const COLAB_CU_PROGRAM_CAP_MILLICCU: u64 = 1_000_000;

/// Computes worst-case Colab Compute Unit reservation in milliccu using ceiling division (`O(1)`).
pub const fn worst_case_colab_milliccu(burn_rate_milliccu_per_hour: u64, max_minutes: u32) -> u64 {
    let prod = (burn_rate_milliccu_per_hour as u128).saturating_mul(max_minutes as u128);
    let ceil_div = (prod.saturating_add(59)) / 60;
    if ceil_div > u64::MAX as u128 {
        u64::MAX
    } else {
        ceil_div as u64
    }
}

/// Integer milliccu (`1 CU = 1_000 milliccu`) admission policy for ephemeral Colab GPU/TPU leases.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColabCuBudgetPolicy {
    /// Maximum concurrent active Colab runtime leases (`N_max`, default `1`).
    pub max_active_slots: u32,
    /// Minimum remaining account balance in milliccu preserved after reservation (`50_000`).
    pub reserve_floor_milliccu: u64,
    /// Maximum cumulative program spend + reservation ceiling in milliccu (`1_000_000`).
    pub program_cap_milliccu: u64,
}

impl ColabCuBudgetPolicy {
    /// Constructs the canonical conservative Colab CU admission policy (`N_max = 1`, `50k` floor, `1M` cap).
    #[must_use]
    pub const fn new() -> Self {
        Self {
            max_active_slots: COLAB_CU_MAX_ACTIVE_SLOTS,
            reserve_floor_milliccu: COLAB_CU_RESERVE_FLOOR_MILLICCU,
            program_cap_milliccu: COLAB_CU_PROGRAM_CAP_MILLICCU,
        }
    }
}

impl Default for ColabCuBudgetPolicy {
    fn default() -> Self {
        Self::new()
    }
}

/// Point-in-time Colab Compute Unit ledger snapshot supplied to [`admit_colab_cu_lease`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColabCuLedgerSnapshot {
    /// Available Colab account balance observed prior to admission in milliccu.
    pub available_balance_milliccu: u64,
    /// Cumulative Colab CU already spent across the program in milliccu.
    pub program_spent_milliccu: u64,
    /// Colab CU currently reserved by active leases in milliccu.
    pub reserved_milliccu: u64,
    /// Count of currently active Colab runtime slots.
    pub active_slots: u32,
    /// Count of unresolved jobs in `SuspectUnreaped`; non-zero forces fail-closed rejection.
    pub suspect_unreaped_count: u64,
}

/// Reason a Colab Compute Unit lease admission request was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColabCuRejectReason {
    /// One or more jobs are in `SuspectUnreaped`; gate fails closed until reconciled.
    SuspectUnreaped,
    /// Request asks for `0` milliccu.
    ZeroReservation,
    /// Active runtime slot count reached `max_active_slots` (`N_max`).
    ActiveSlotLimitReached {
        /// Currently active runtime slots.
        active_slots: u32,
        /// Configured slot cap (`N_max`).
        max_active_slots: u32,
    },
    /// Reservation would drop account balance below `reserve_floor_milliccu`.
    ReserveFloorBreached {
        /// Projected post-lease account balance in milliccu.
        projected_balance_milliccu: u64,
        /// Configured reserve floor in milliccu.
        reserve_floor_milliccu: u64,
    },
    /// Cumulative program spend + reservation would exceed `program_cap_milliccu`.
    ProgramCapExceeded {
        /// Projected cumulative program commitment in milliccu.
        projected_program_milliccu: u64,
        /// Configured program cap in milliccu.
        program_cap_milliccu: u64,
    },
}

impl ColabCuRejectReason {
    /// Returns a stable machine-readable description of the rejection reason.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SuspectUnreaped => "fail-closed: unresolved SuspectUnreaped Colab runtime exists",
            Self::ZeroReservation => "colab reservation must be >= 1 milliccu",
            Self::ActiveSlotLimitReached { .. } => "active Colab runtime slot limit reached",
            Self::ReserveFloorBreached { .. } => "breaches 50.000 CU reserve floor",
            Self::ProgramCapExceeded { .. } => "exceeds 1000.000 CU cumulative program cap",
        }
    }
}

/// Outcome of [`admit_colab_cu_lease`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColabCuAdmissionDecision {
    /// Lease is admitted with post-reservation headroom diagnostics.
    Admit {
        /// Admitted worst-case reservation in milliccu.
        reserved_milliccu: u64,
        /// Remaining spendable balance above `reserve_floor_milliccu` in milliccu.
        remaining_above_floor_milliccu: u64,
        /// Remaining cumulative program budget below `program_cap_milliccu` in milliccu.
        remaining_program_headroom_milliccu: u64,
    },
    /// Lease is rejected for the given reason.
    Reject(ColabCuRejectReason),
}

/// Evaluates fail-closed Colab Compute Unit lease admission in overflow-safe integer milliccu (`O(1)`).
#[must_use]
pub const fn admit_colab_cu_lease(
    policy: &ColabCuBudgetPolicy,
    snap: &ColabCuLedgerSnapshot,
    requested_milliccu: u64,
) -> ColabCuAdmissionDecision {
    if snap.suspect_unreaped_count > 0 {
        return ColabCuAdmissionDecision::Reject(ColabCuRejectReason::SuspectUnreaped);
    }
    if requested_milliccu == 0 {
        return ColabCuAdmissionDecision::Reject(ColabCuRejectReason::ZeroReservation);
    }
    if snap.active_slots >= policy.max_active_slots {
        return ColabCuAdmissionDecision::Reject(ColabCuRejectReason::ActiveSlotLimitReached {
            active_slots: snap.active_slots,
            max_active_slots: policy.max_active_slots,
        });
    }

    let balance = snap.available_balance_milliccu as u128;
    let committed_balance = (snap.reserved_milliccu as u128) + (requested_milliccu as u128);
    let required_balance = committed_balance + (policy.reserve_floor_milliccu as u128);
    if balance < required_balance {
        let projected_balance = snap
            .available_balance_milliccu
            .saturating_sub(snap.reserved_milliccu)
            .saturating_sub(requested_milliccu);
        return ColabCuAdmissionDecision::Reject(ColabCuRejectReason::ReserveFloorBreached {
            projected_balance_milliccu: projected_balance,
            reserve_floor_milliccu: policy.reserve_floor_milliccu,
        });
    }

    let projected_program = (snap.program_spent_milliccu as u128)
        + (snap.reserved_milliccu as u128)
        + (requested_milliccu as u128);
    let cap = policy.program_cap_milliccu as u128;
    if projected_program > cap {
        let clamped = if projected_program > u64::MAX as u128 {
            u64::MAX
        } else {
            projected_program as u64
        };
        return ColabCuAdmissionDecision::Reject(ColabCuRejectReason::ProgramCapExceeded {
            projected_program_milliccu: clamped,
            program_cap_milliccu: policy.program_cap_milliccu,
        });
    }

    ColabCuAdmissionDecision::Admit {
        reserved_milliccu: requested_milliccu,
        remaining_above_floor_milliccu: (balance - required_balance) as u64,
        remaining_program_headroom_milliccu: (cap - projected_program) as u64,
    }
}
