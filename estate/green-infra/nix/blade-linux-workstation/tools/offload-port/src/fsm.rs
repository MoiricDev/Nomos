//! Pure Sans-I/O finite-state machine (`schema_version = 2`), integer `u64` micro-USD
//! budget gate, monotonic lease fencing, and Howard Hinnant O(1) UTC calendar math.

pub const SCHEMA_VERSION: u32 = 2;
pub const MONTHLY_HARD_CAP_MICRO_USD: u64 = 40_000_000;
pub const MONTHLY_SOFT_CAP_MICRO_USD: u64 = 36_000_000;
pub const DAILY_REF_CAP_MICRO_USD: u64 = 1_330_000;
pub const DRAIN_MAX_SECS: u64 = 25;
pub const TEARDOWN_MAX_RETRIES: u32 = 3;
pub const GCE_MIN_BILL_SECS: u64 = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Profile {
    BuildCuda,
    BuildFast,
    MemQuant,
}

impl Profile {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "build-cuda" => Some(Self::BuildCuda),
            "build-fast" => Some(Self::BuildFast),
            "mem-quant" => Some(Self::MemQuant),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::BuildCuda => "build-cuda",
            Self::BuildFast => "build-fast",
            Self::MemQuant => "mem-quant",
        }
    }

    pub const fn machine_type(self) -> &'static str {
        match self {
            Self::BuildCuda => "c3-highcpu-22",
            Self::BuildFast => "c2d-highcpu-32",
            Self::MemQuant => "c3-highmem-8",
        }
    }

    pub const fn rate_micro_usd_per_hr(self) -> u64 {
        match self {
            Self::BuildCuda => 360_000,
            Self::BuildFast => 540_000,
            Self::MemQuant => 180_000,
        }
    }

    pub const fn default_mins(self) -> u64 {
        60
    }

    pub const fn hard_cap_mins(self) -> u64 {
        match self {
            Self::BuildCuda | Self::BuildFast => 120,
            Self::MemQuant => 180,
        }
    }
}

/// Computes worst-case or reconciled cost in integer micro-USD with GCE 60s billing floor.
pub fn cost_micro_usd(profile: Profile, secs: u64) -> u64 {
    let billed = secs.max(GCE_MIN_BILL_SECS);
    billed
        .saturating_mul(profile.rate_micro_usd_per_hr())
        .div_ceil(3600)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Init,
    Admitted,
    Provisioning,
    Running,
    DrainingCache,
    Teardown,
    SuspectUnreaped,
    VerifiedReaped,
    Archived,
}

impl State {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "INIT" => Some(Self::Init), "ADMITTED" => Some(Self::Admitted),
            "PROVISIONING" => Some(Self::Provisioning), "RUNNING" => Some(Self::Running),
            "DRAINING_CACHE" => Some(Self::DrainingCache), "TEARDOWN" => Some(Self::Teardown),
            "SUSPECT_UNREAPED" => Some(Self::SuspectUnreaped),
            "VERIFIED_REAPED" => Some(Self::VerifiedReaped), "ARCHIVED" => Some(Self::Archived),
            _ => None,
        }
    }

    pub const fn is_cloud_bearing(self) -> bool {
        matches!(self, Self::Provisioning | Self::Running | Self::DrainingCache | Self::Teardown)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    BudgetAdmitted,
    CreateOk,
    CreateErrorOrTimeout,
    SshReadyAndKeyLoaded,
    ProvisionTimeoutOrError,
    JobExited,
    WallTimeout,
    PreemptedDeadOrUnreachable,
    DrainComplete,
    DrainTimeoutOrLost,
    TeardownVerifiedGone,
    TeardownRetryFailed,
    ReconcilerVerifiedGone,
    LedgerReconciled,
    LeaseExpired,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TransitionError {
    pub from: State,
    pub event: Event,
}

/// Total, deterministic FSM transition function (`schema_version = 2`).
pub fn transition(from: State, event: Event, teardown_retries: u32) -> Result<State, TransitionError> {
    use Event as E;
    use State as S;
    let next = match (from, event) {
        (S::Init, E::BudgetAdmitted) => S::Admitted,
        (S::Admitted, E::CreateOk) => S::Provisioning,
        (S::Admitted, E::CreateErrorOrTimeout | E::LeaseExpired) => S::Teardown,
        (S::Provisioning, E::SshReadyAndKeyLoaded) => S::Running,
        (S::Provisioning, E::ProvisionTimeoutOrError | E::LeaseExpired) => S::Teardown,
        (S::Running, E::JobExited | E::WallTimeout) => S::DrainingCache,
        (S::Running, E::PreemptedDeadOrUnreachable | E::LeaseExpired) => S::Teardown,
        (S::DrainingCache, E::DrainComplete | E::DrainTimeoutOrLost | E::PreemptedDeadOrUnreachable | E::LeaseExpired) => S::Teardown,
        (S::Teardown, E::TeardownVerifiedGone) => S::VerifiedReaped,
        (S::Teardown, E::TeardownRetryFailed) => {
            if teardown_retries.saturating_add(1) >= TEARDOWN_MAX_RETRIES {
                S::SuspectUnreaped
            } else {
                S::Teardown
            }
        }
        (S::SuspectUnreaped, E::ReconcilerVerifiedGone) => S::VerifiedReaped,
        (S::VerifiedReaped, E::LedgerReconciled) => S::Archived,
        _ => return Err(TransitionError { from, event }),
    };
    Ok(next)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BudgetSnapshot {
    pub fixed_overhead_micro_usd: u64,
    pub month_spot_spent_micro_usd: u64,
    pub month_reserved_micro_usd: u64,
    pub today_spent_micro_usd: u64,
    pub today_reserved_micro_usd: u64,
    pub suspect_unreaped_count: u64,
    pub active_lease_count: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BudgetDecision {
    Admit {
        worst_case_micro_usd: u64,
        projected_month_end_micro_usd: u64,
        remaining_soft_headroom_micro_usd: u64,
    },
    Reject(&'static str),
}

pub fn evaluate_admission(
    snap: &BudgetSnapshot,
    worst_case_micro_usd: u64,
    day_of_month: u32,
) -> BudgetDecision {
    if snap.suspect_unreaped_count > 0 {
        return BudgetDecision::Reject("fail-closed: unresolved SUSPECT_UNREAPED job exists");
    }
    let today_total = snap.today_spent_micro_usd
        .saturating_add(snap.today_reserved_micro_usd)
        .saturating_add(worst_case_micro_usd);
    if today_total > DAILY_REF_CAP_MICRO_USD {
        return BudgetDecision::Reject("exceeds $1.33/day reference cap");
    }

    let month_spot_committed = snap.month_spot_spent_micro_usd
        .saturating_add(snap.month_reserved_micro_usd)
        .saturating_add(worst_case_micro_usd);
    let total_committed = snap.fixed_overhead_micro_usd.saturating_add(month_spot_committed);
    if total_committed >= MONTHLY_SOFT_CAP_MICRO_USD {
        return BudgetDecision::Reject("reaches $36.00/mo soft safety gate");
    }

    let smooth_day = u64::from(day_of_month.clamp(1, 31).max(3));
    let projected_spot = month_spot_committed.saturating_mul(30) / smooth_day;
    let projected_total = snap
        .fixed_overhead_micro_usd
        .saturating_add(projected_spot);
    if projected_total >= MONTHLY_HARD_CAP_MICRO_USD {
        return BudgetDecision::Reject("projected month-end trajectory hits $40.00/mo ceiling");
    }

    let remaining_soft = MONTHLY_SOFT_CAP_MICRO_USD.saturating_sub(total_committed);
    BudgetDecision::Admit {
        worst_case_micro_usd,
        projected_month_end_micro_usd: projected_total,
        remaining_soft_headroom_micro_usd: remaining_soft,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lease {
    pub owner_pid: u32,
    pub generation: u64,
    pub lease_expires_mono_ns: u64,
}

impl Lease {
    pub const fn is_stale(&self, now_mono_ns: u64, owner_pid_alive: bool) -> bool {
        !owner_pid_alive || now_mono_ns >= self.lease_expires_mono_ns
    }
}

/// Pure O(1) civil UTC `(YYYY-MM, day, day_start_epoch)` from Unix epoch seconds.
pub fn utc_calendar_from_epoch(epoch_secs: i64) -> (String, u32, i64) {
    let day_start = epoch_secs - epoch_secs.rem_euclid(86_400);
    let z = epoch_secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = if m <= 2 { y + 1 } else { y };
    (format!("{year:04}-{m:02}"), d, day_start)
}

/// Parses `/proc/uptime` field 1 (`"12345.67 ..."`) into monotonic boot nanoseconds without `unsafe`.
pub fn parse_proc_uptime_ns(content: &str) -> Option<u64> {
    let token = content.split_ascii_whitespace().next()?;
    let (secs_s, frac_s) = token.split_once('.').unwrap_or((token, "0"));
    let secs: u64 = secs_s.parse().ok()?;
    let mut frac_ns: u64 = 0;
    let mut scale: u64 = 100_000_000;
    for b in frac_s.bytes().take(9) {
        if !b.is_ascii_digit() {
            return None;
        }
        frac_ns += u64::from(b - b'0') * scale;
        scale /= 10;
    }
    secs.checked_mul(1_000_000_000)?.checked_add(frac_ns)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_gce_60s_billing_floor_and_calendar_math() {
        assert_eq!(cost_micro_usd(Profile::BuildCuda, 1), 6_000);
        assert_eq!(cost_micro_usd(Profile::BuildCuda, 3600), 360_000);
        let (ym, day, start) = utc_calendar_from_epoch(1_796_523_821);
        assert_eq!(ym, "2026-12");
        assert_eq!(day, 6);
        assert_eq!(start % 86_400, 0);
        assert_eq!(parse_proc_uptime_ns("123.45 999.00\n"), Some(123_450_000_000));
    }

    #[test]
    fn budget_gate_blocks_suspect_and_smooths_day1() {
        let mut snap = BudgetSnapshot {
            fixed_overhead_micro_usd: 1_000_000,
            month_spot_spent_micro_usd: 0,
            month_reserved_micro_usd: 0,
            today_spent_micro_usd: 0,
            today_reserved_micro_usd: 0,
            suspect_unreaped_count: 0,
            active_lease_count: 0,
        };
        assert!(matches!(evaluate_admission(&snap, 360_000, 1), BudgetDecision::Admit { .. }));
        assert!(matches!(evaluate_admission(&snap, 1_400_000, 10), BudgetDecision::Reject(_)));
        snap.suspect_unreaped_count = 1;
        assert!(matches!(evaluate_admission(&snap, 6_000, 10), BudgetDecision::Reject(_)));
    }
}
