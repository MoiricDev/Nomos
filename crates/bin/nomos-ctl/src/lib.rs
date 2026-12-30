//! Operator CLI composition root for Nomos offload, audit, and mesh status.
//!
//! Wires `nomos-app::offload`, `nomos-core`, `nomos-store-sqlite`, and
//! `nomos-substrate-linux` behind a zero-dependency `std::env::args()` parser.

pub mod capabilities;
pub mod io;
pub mod mesh;
pub mod observability_live;

use std::fmt;
use std::path::PathBuf;

use nomos_app::offload::{LaunchPlanError, LaunchPlanRequest, plan_and_admit_launch};
use nomos_core::nix::store_path::StorePathBasename;
use nomos_core::offload::budget::{BudgetDecision, DAILY_CAP, HARD_CAP, SOFT_CAP};
use nomos_core::offload::fsm::OffloadEffect;
use nomos_core::offload::profiles::PROFILES;
use nomos_store::{LeaseStore, OffloadLedger, StoreError};
use nomos_store_sqlite::SqliteStore;
use nomos_substrate_linux::boot_clock::current_clock_stamp;
use serde_json::{Value, json};

/// Parsed `nomos-ctl` CLI command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Emit the compiled Spot profile table as JSON.
    ProfilesJson,
    /// Query live micro-USD budget headroom from SQLite.
    Budget {
        /// Path to the SQLite ledger database.
        db: PathBuf,
        /// Optional billing month override (`YYYY-MM`).
        month: Option<String>,
        /// Optional billing day override (`YYYY-MM-DD`).
        day: Option<String>,
    },
    /// Plan and atomically admit an offload burst launch.
    BurstPlan {
        /// Spot machine profile name.
        profile: String,
        /// Requested runtime cap in minutes.
        mins: u32,
        /// Unique job identifier (`<job>` in `offload-<job>`).
        job_id: String,
        /// Path to the SQLite ledger database.
        db: PathBuf,
        /// Optional billing month override (`YYYY-MM`).
        month: Option<String>,
        /// Optional billing day override (`YYYY-MM-DD`).
        day: Option<String>,
    },
    /// Validate a derivation store basename, admit Spot budget, and emit a closure staging plan.
    BurstBuildClosure {
        /// Derivation store basename (`<32-char-nixbase32>-<name>.drv`).
        drv: String,
        /// Spot machine profile name.
        profile: String,
        /// Requested runtime cap in minutes.
        mins: u32,
        /// Unique job identifier (`<job>` in `offload-<job>`).
        job_id: String,
        /// Path to the SQLite ledger database.
        db: PathBuf,
        /// Optional billing month override (`YYYY-MM`).
        month: Option<String>,
        /// Optional billing day override (`YYYY-MM-DD`).
        day: Option<String>,
    },
    /// Report active leases, suspect-unreaped counts, and optional GCS prefix byte audit.
    Audit {
        /// Path to the SQLite ledger database.
        db: PathBuf,
        /// Optional billing month override (`YYYY-MM`).
        month: Option<String>,
        /// Optional billing day override (`YYYY-MM-DD`).
        day: Option<String>,
        /// Optional GCS bucket for prefix byte audit (`--gcs-bucket`).
        gcs_bucket: Option<String>,
        /// Optional GCS object prefix (`--gcs-prefix`, default `""`).
        gcs_prefix: Option<String>,
    },
    /// Mesh control-plane subcommands (`derive-ula`, `enroll`, `admit`, `revoke`, `ipv4-bridge`, `status`).
    Mesh(mesh::MeshCommand),
    /// Composable capability introspection and domain pipeline subcommands (ADR 0040).
    Capability {
        /// Parsed capability subcommand.
        command: capabilities::CapabilityCommand,
        /// Shared stream options (`--input`, `--output`, `--format`).
        io: io::IoOptions,
    },
}

/// Errors returned during CLI argument parsing or command execution.
#[derive(Debug)]
pub enum CliError {
    /// Invalid or missing CLI flags/arguments.
    Usage(String),
    /// SQLite store or ledger error.
    Store(StoreError),
    /// Offload launch planning error.
    Launch(LaunchPlanError),
    /// Stream or file I/O failure.
    Io(String),
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usage(msg) => write!(f, "usage error: {msg}"),
            Self::Store(err) => write!(f, "{err}"),
            Self::Launch(err) => write!(f, "{err}"),
            Self::Io(msg) => write!(f, "I/O error: {msg}"),
        }
    }
}

impl std::error::Error for CliError {}

impl From<StoreError> for CliError {
    fn from(err: StoreError) -> Self {
        Self::Store(err)
    }
}

impl From<LaunchPlanError> for CliError {
    fn from(err: LaunchPlanError) -> Self {
        Self::Launch(err)
    }
}

/// Parses `nomos-ctl` arguments from an iterator (excluding the program name).
///
/// Complexity: $O(\lvert A \rvert)$ in the number of CLI arguments; $O(\lvert A \rvert)$ auxiliary space.
pub fn parse_args<I, S>(args: I) -> Result<Command, CliError>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let items: Vec<String> = args.into_iter().map(Into::into).collect();
    let Some(sub) = items.first().map(String::as_str) else {
        return Err(CliError::Usage(
            "expected subcommand: capabilities | profiles | budget | burst | audit | mesh | machine | clock | lease | retry | request-id | nix | dataplane | seam | halda | silicon | observability"
                .to_owned(),
        ));
    };

    match sub {
        "capabilities" => {
            let (command, io) = capabilities::parse_capabilities_args(&items[1..])?;
            Ok(Command::Capability { command, io })
        }
        "profiles" => {
            if items.get(1).map(String::as_str) == Some("--json") && items.len() == 2 {
                Ok(Command::ProfilesJson)
            } else {
                Err(CliError::Usage(
                    "usage: nomos-ctl profiles --json".to_owned(),
                ))
            }
        }
        "budget" => {
            if items.get(1).map(String::as_str) == Some("admit") {
                let (command, io) =
                    capabilities::parse_capability_subcommand("budget", &items[1..])?;
                Ok(Command::Capability { command, io })
            } else {
                parse_budget_args(&items[1..])
            }
        }
        "burst" => match items.get(1).map(String::as_str) {
            Some("plan") => parse_burst_plan_args(&items[2..]),
            Some("build-closure") => parse_burst_build_closure_args(&items[2..]),
            _ => Err(CliError::Usage(
                "usage: nomos-ctl burst <plan|build-closure> ...".to_owned(),
            )),
        },
        "audit" => parse_audit_args(&items[1..]),
        "mesh" => Ok(Command::Mesh(mesh::parse_mesh_args(&items[1..])?)),
        "machine" | "clock" | "lease" | "retry" | "request-id" | "nix" | "dataplane" | "seam"
        | "halda" | "silicon" | "observability" => {
            let (command, io) = capabilities::parse_capability_subcommand(sub, &items[1..])?;
            Ok(Command::Capability { command, io })
        }
        other => Err(CliError::Usage(format!("unknown subcommand `{other}`"))),
    }
}

pub(crate) fn take_flag_value(
    args: &[String],
    idx: &mut usize,
    flag: &str,
) -> Result<String, CliError> {
    *idx += 1;
    let val = args
        .get(*idx)
        .ok_or_else(|| CliError::Usage(format!("missing value for {flag}")))?;
    if val.starts_with("--") {
        return Err(CliError::Usage(format!(
            "missing value for {flag} (got `{val}`)"
        )));
    }
    Ok(val.clone())
}

pub(crate) fn parse_canonical_uint<T: std::str::FromStr>(
    raw: &str,
    flag: &str,
) -> Result<T, CliError> {
    if !raw.bytes().all(|b| b.is_ascii_digit()) || (raw.len() > 1 && raw.starts_with('0')) {
        return Err(CliError::Usage(format!("invalid {flag} `{raw}`")));
    }
    raw.parse::<T>()
        .map_err(|_| CliError::Usage(format!("invalid {flag} `{raw}`")))
}

pub(crate) fn set_once<T>(slot: &mut Option<T>, value: T, flag: &str) -> Result<(), CliError> {
    if slot.is_some() {
        return Err(CliError::Usage(format!("duplicate flag `{flag}`")));
    }
    *slot = Some(value);
    Ok(())
}

fn parse_budget_args(args: &[String]) -> Result<Command, CliError> {
    let mut db = None;
    let mut month = None;
    let mut day = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--db" => set_once(
                &mut db,
                PathBuf::from(take_flag_value(args, &mut i, "--db")?),
                "--db",
            )?,
            "--month" => set_once(
                &mut month,
                take_flag_value(args, &mut i, "--month")?,
                "--month",
            )?,
            "--day" => set_once(&mut day, take_flag_value(args, &mut i, "--day")?, "--day")?,
            other => {
                return Err(CliError::Usage(format!(
                    "unknown flag `{other}` for budget"
                )));
            }
        }
        i += 1;
    }
    let db = db.ok_or_else(|| CliError::Usage("budget requires --db <path>".to_owned()))?;
    Ok(Command::Budget { db, month, day })
}

fn parse_audit_args(args: &[String]) -> Result<Command, CliError> {
    let mut db = None;
    let mut month = None;
    let mut day = None;
    let mut gcs_bucket = None;
    let mut gcs_prefix = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--db" => set_once(
                &mut db,
                PathBuf::from(take_flag_value(args, &mut i, "--db")?),
                "--db",
            )?,
            "--month" => set_once(
                &mut month,
                take_flag_value(args, &mut i, "--month")?,
                "--month",
            )?,
            "--day" => set_once(&mut day, take_flag_value(args, &mut i, "--day")?, "--day")?,
            "--gcs-bucket" => set_once(
                &mut gcs_bucket,
                take_flag_value(args, &mut i, "--gcs-bucket")?,
                "--gcs-bucket",
            )?,
            "--gcs-prefix" => set_once(
                &mut gcs_prefix,
                take_flag_value(args, &mut i, "--gcs-prefix")?,
                "--gcs-prefix",
            )?,
            other => return Err(CliError::Usage(format!("unknown flag `{other}` for audit"))),
        }
        i += 1;
    }
    let db = db.ok_or_else(|| CliError::Usage("audit requires --db <path>".to_owned()))?;
    Ok(Command::Audit {
        db,
        month,
        day,
        gcs_bucket,
        gcs_prefix,
    })
}

fn parse_burst_plan_args(args: &[String]) -> Result<Command, CliError> {
    let mut profile = None;
    let mut mins = None;
    let mut job_id = None;
    let mut db = None;
    let mut month = None;
    let mut day = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--profile" => set_once(
                &mut profile,
                take_flag_value(args, &mut i, "--profile")?,
                "--profile",
            )?,
            "--mins" => {
                let raw = take_flag_value(args, &mut i, "--mins")?;
                let parsed: u32 = parse_canonical_uint(&raw, "--mins")?;
                set_once(&mut mins, parsed, "--mins")?;
            }
            "--job-id" => set_once(
                &mut job_id,
                take_flag_value(args, &mut i, "--job-id")?,
                "--job-id",
            )?,
            "--db" => set_once(
                &mut db,
                PathBuf::from(take_flag_value(args, &mut i, "--db")?),
                "--db",
            )?,
            "--month" => set_once(
                &mut month,
                take_flag_value(args, &mut i, "--month")?,
                "--month",
            )?,
            "--day" => set_once(&mut day, take_flag_value(args, &mut i, "--day")?, "--day")?,
            other => {
                return Err(CliError::Usage(format!(
                    "unknown flag `{other}` for burst plan"
                )));
            }
        }
        i += 1;
    }
    Ok(Command::BurstPlan {
        profile: profile
            .ok_or_else(|| CliError::Usage("burst plan requires --profile <name>".to_owned()))?,
        mins: mins.ok_or_else(|| CliError::Usage("burst plan requires --mins <u32>".to_owned()))?,
        job_id: job_id
            .ok_or_else(|| CliError::Usage("burst plan requires --job-id <id>".to_owned()))?,
        db: db.ok_or_else(|| CliError::Usage("burst plan requires --db <path>".to_owned()))?,
        month,
        day,
    })
}

fn parse_burst_build_closure_args(args: &[String]) -> Result<Command, CliError> {
    let mut drv = None;
    let mut profile = None;
    let mut mins = None;
    let mut job_id = None;
    let mut db = None;
    let mut month = None;
    let mut day = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--drv" => set_once(&mut drv, take_flag_value(args, &mut i, "--drv")?, "--drv")?,
            "--profile" => set_once(
                &mut profile,
                take_flag_value(args, &mut i, "--profile")?,
                "--profile",
            )?,
            "--mins" => {
                let raw = take_flag_value(args, &mut i, "--mins")?;
                let parsed: u32 = parse_canonical_uint(&raw, "--mins")?;
                set_once(&mut mins, parsed, "--mins")?;
            }
            "--job-id" => set_once(
                &mut job_id,
                take_flag_value(args, &mut i, "--job-id")?,
                "--job-id",
            )?,
            "--db" => set_once(
                &mut db,
                PathBuf::from(take_flag_value(args, &mut i, "--db")?),
                "--db",
            )?,
            "--month" => set_once(
                &mut month,
                take_flag_value(args, &mut i, "--month")?,
                "--month",
            )?,
            "--day" => set_once(&mut day, take_flag_value(args, &mut i, "--day")?, "--day")?,
            other => {
                return Err(CliError::Usage(format!(
                    "unknown flag `{other}` for burst build-closure"
                )));
            }
        }
        i += 1;
    }
    let drv = drv.ok_or_else(|| {
        CliError::Usage("burst build-closure requires --drv <store-basename>".to_owned())
    })?;
    let parsed_drv = StorePathBasename::new(&drv)
        .map_err(|err| CliError::Usage(format!("invalid --drv `{drv}`: {err}")))?;
    if !parsed_drv.name().ends_with(".drv") {
        return Err(CliError::Usage(format!(
            "invalid --drv `{drv}`: basename must end with `.drv`"
        )));
    }
    Ok(Command::BurstBuildClosure {
        drv: parsed_drv.as_str().to_owned(),
        profile: profile.ok_or_else(|| {
            CliError::Usage("burst build-closure requires --profile <name>".to_owned())
        })?,
        mins: mins.ok_or_else(|| {
            CliError::Usage("burst build-closure requires --mins <u32>".to_owned())
        })?,
        job_id: job_id.ok_or_else(|| {
            CliError::Usage("burst build-closure requires --job-id <id>".to_owned())
        })?,
        db: db.ok_or_else(|| {
            CliError::Usage("burst build-closure requires --db <path>".to_owned())
        })?,
        month,
        day,
    })
}

/// Converts Unix epoch seconds to `(year, month, day)` in UTC.
fn epoch_secs_to_ymd(secs: u64) -> (i64, u32, u32) {
    let days = (secs / 86_400) as i64;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    (year, m as u32, d as u32)
}

fn resolve_billing_keys(
    wall_epoch_secs: u64,
    month_override: Option<&str>,
    day_override: Option<&str>,
) -> Result<(String, String, u32), CliError> {
    let (y, m, d) = epoch_secs_to_ymd(wall_epoch_secs);
    let month = month_override
        .map(str::to_owned)
        .unwrap_or_else(|| format!("{y:04}-{m:02}"));
    let day = day_override
        .map(str::to_owned)
        .unwrap_or_else(|| format!("{y:04}-{m:02}-{d:02}"));
    let day_of_month = day
        .rsplit('-')
        .next()
        .and_then(|s| s.parse::<u32>().ok())
        .filter(|&v| (1..=31).contains(&v))
        .ok_or_else(|| CliError::Usage(format!("invalid --day `{day}` (expected YYYY-MM-DD)")))?;
    Ok((month, day, day_of_month))
}

pub(crate) fn effect_label(effect: OffloadEffect) -> String {
    match effect {
        OffloadEffect::PersistState => "PersistState".to_owned(),
        OffloadEffect::ProvisionInstance { zone } => format!("ProvisionInstance({zone})"),
        OffloadEffect::DrainCache => "DrainCache".to_owned(),
        OffloadEffect::TeardownInstance => "TeardownInstance".to_owned(),
        OffloadEffect::MarkSuspectUnreaped => "MarkSuspectUnreaped".to_owned(),
        OffloadEffect::ReconcileLedger => "ReconcileLedger".to_owned(),
        OffloadEffect::RejectTransition { from, event } => {
            format!("RejectTransition({from:?},{event:?})")
        }
        OffloadEffect::RejectStockout { state } => format!("RejectStockout({state:?})"),
    }
}

/// Executes a parsed [`Command`] and returns its JSON output value.
///
/// Complexity: $O(\lvert P \rvert + \lvert L \rvert + B)$ where $\lvert P \rvert$ is the compiled
/// profile count, $\lvert L \rvert$ is the active lease count, and $B$ is JSON input byte length.
pub fn execute(cmd: &Command) -> Result<Value, CliError> {
    execute_with_status(cmd).map(|outcome| outcome.value)
}

/// Executes a parsed [`Command`] and returns its [`io::ExecutionOutcome`] including exit code and stream options.
///
/// Complexity: $O(\lvert P \rvert + \lvert L \rvert + B)$ time and $O(\lvert L \rvert + B)$ auxiliary space.
pub fn execute_with_status(cmd: &Command) -> Result<io::ExecutionOutcome, CliError> {
    if let Command::Capability { command, io } = cmd {
        let (value, exit_code) = match capabilities::execute_capability(command) {
            Ok(pair) => pair,
            Err(CliError::Usage(msg))
                if matches!(
                    command,
                    capabilities::CapabilityCommand::SiliconAdmitRatchetPromotion { .. }
                ) && io.format != io::OutputFormat::Text =>
            {
                (
                    json!({
                        "ok": false,
                        "error_code": "invalid_input",
                        "error": msg,
                    }),
                    2,
                )
            }
            Err(err) => return Err(err),
        };
        return Ok(io::ExecutionOutcome {
            value,
            exit_code,
            output: io.output.clone(),
            format: io.format,
        });
    }
    if let Command::Mesh(mesh::MeshCommand::DeriveUla { io, .. }) = cmd {
        let value = match cmd {
            Command::Mesh(mesh_cmd) => mesh::execute_mesh(mesh_cmd)?,
            _ => unreachable!(),
        };
        return Ok(io::ExecutionOutcome {
            value,
            exit_code: 0,
            output: io.output.clone(),
            format: io.format,
        });
    }
    let value = execute_legacy(cmd)?;
    Ok(io::ExecutionOutcome {
        value,
        exit_code: 0,
        output: None,
        format: io::OutputFormat::Json,
    })
}

fn execute_legacy(cmd: &Command) -> Result<Value, CliError> {
    match cmd {
        Command::ProfilesJson => {
            let profiles: Vec<Value> = PROFILES
                .iter()
                .map(|p| {
                    json!({
                        "machine_type": p.machine_type,
                        "vcpus": p.vcpus,
                        "ram_gib": p.ram_gib,
                        "spot_uusd_per_sec": p.spot_uusd_per_sec,
                        "supports_lssd": p.supports_lssd,
                        "requires_hyperdisk": p.requires_hyperdisk,
                        "default_mins": p.default_mins,
                        "hard_cap_mins": p.hard_cap_mins,
                    })
                })
                .collect();
            Ok(json!({ "profiles": profiles }))
        }
        Command::Budget { db, month, day } => {
            let now = current_clock_stamp(0);
            let (month_key, day_key, _) =
                resolve_billing_keys(now.wall_epoch_secs, month.as_deref(), day.as_deref())?;
            let store = SqliteStore::open(db)?;
            let snap = store.read_budget_snapshot(&month_key, &day_key)?;
            Ok(json!({
                "month": month_key,
                "day": day_key,
                "fixed_overhead_uusd": snap.fixed_overhead_uusd,
                "month_spot_spent_uusd": snap.month_spot_spent_uusd,
                "month_reserved_uusd": snap.month_reserved_uusd,
                "today_spent_uusd": snap.today_spent_uusd,
                "today_reserved_uusd": snap.today_reserved_uusd,
                "suspect_unreaped_count": snap.suspect_unreaped_count,
                "active_lease_count": snap.active_lease_count,
                "daily_cap_uusd": DAILY_CAP,
                "soft_cap_uusd": SOFT_CAP,
                "hard_cap_uusd": HARD_CAP,
            }))
        }
        Command::BurstPlan {
            profile,
            mins,
            job_id,
            db,
            month,
            day,
        } => {
            let now = current_clock_stamp(0);
            let (month_key, day_key, day_of_month) =
                resolve_billing_keys(now.wall_epoch_secs, month.as_deref(), day.as_deref())?;
            let mut store = SqliteStore::open(db)?;
            let req = LaunchPlanRequest {
                job_id: job_id.clone(),
                profile_name: profile.clone(),
                mins: *mins,
                month: month_key,
                day: day_key,
                day_of_month,
                now,
            };
            let outcome = plan_and_admit_launch(&mut store, &req)?;
            let effects: Vec<String> = outcome.effects.iter().copied().map(effect_label).collect();
            let (decision_str, worst_case, projected, remaining, reject_reason) =
                match outcome.decision {
                    BudgetDecision::Admit {
                        worst_case_uusd,
                        projected_month_end_uusd,
                        remaining_soft_headroom_uusd,
                    } => (
                        "admit",
                        Some(worst_case_uusd),
                        Some(projected_month_end_uusd),
                        Some(remaining_soft_headroom_uusd),
                        None,
                    ),
                    BudgetDecision::Reject(reason) => {
                        ("reject", None, None, None, Some(reason.as_str()))
                    }
                };
            Ok(json!({
                "job_id": outcome.job_id,
                "profile": outcome.profile.machine_type,
                "mins": mins,
                "decision": decision_str,
                "worst_case_uusd": worst_case,
                "projected_month_end_uusd": projected,
                "remaining_soft_headroom_uusd": remaining,
                "reject_reason": reject_reason,
                "state": outcome.next_state.map(|s| format!("{:?}", s.state)),
                "zone": outcome.next_state.map(|s| s.zone()),
                "effects": effects,
            }))
        }
        Command::BurstBuildClosure {
            drv,
            profile,
            mins,
            job_id,
            db,
            month,
            day,
        } => {
            let parsed_drv = StorePathBasename::new(drv)
                .map_err(|err| CliError::Usage(format!("invalid --drv `{drv}`: {err}")))?;
            if !parsed_drv.name().ends_with(".drv") {
                return Err(CliError::Usage(format!(
                    "invalid --drv `{drv}`: basename must end with `.drv`"
                )));
            }
            let now = current_clock_stamp(0);
            let (month_key, day_key, day_of_month) =
                resolve_billing_keys(now.wall_epoch_secs, month.as_deref(), day.as_deref())?;
            let mut store = SqliteStore::open(db)?;
            let req = LaunchPlanRequest {
                job_id: job_id.clone(),
                profile_name: profile.clone(),
                mins: *mins,
                month: month_key,
                day: day_key,
                day_of_month,
                now,
            };
            let outcome = plan_and_admit_launch(&mut store, &req)?;
            let effects: Vec<String> = outcome.effects.iter().copied().map(effect_label).collect();
            let (decision_str, worst_case, projected, remaining, reject_reason) =
                match outcome.decision {
                    BudgetDecision::Admit {
                        worst_case_uusd,
                        projected_month_end_uusd,
                        remaining_soft_headroom_uusd,
                    } => (
                        "admit",
                        Some(worst_case_uusd),
                        Some(projected_month_end_uusd),
                        Some(remaining_soft_headroom_uusd),
                        None,
                    ),
                    BudgetDecision::Reject(reason) => {
                        ("reject", None, None, None, Some(reason.as_str()))
                    }
                };
            Ok(json!({
                "drv": parsed_drv.as_str(),
                "drv_store_path": parsed_drv.canonical_path(),
                "job_id": outcome.job_id,
                "profile": outcome.profile.machine_type,
                "mins": mins,
                "decision": decision_str,
                "worst_case_uusd": worst_case,
                "projected_month_end_uusd": projected,
                "remaining_soft_headroom_uusd": remaining,
                "reject_reason": reject_reason,
                "state": outcome.next_state.map(|s| format!("{:?}", s.state)),
                "zone": outcome.next_state.map(|s| s.zone()),
                "effects": effects,
                "staging_upload_order": ["nar/<file>", "nix-cache-info", "<hash>.narinfo"],
            }))
        }
        Command::Audit {
            db,
            month,
            day,
            gcs_bucket,
            gcs_prefix,
        } => {
            let now = current_clock_stamp(0);
            let (month_key, day_key, _) =
                resolve_billing_keys(now.wall_epoch_secs, month.as_deref(), day.as_deref())?;
            let store = SqliteStore::open(db)?;
            let snap = store.read_budget_snapshot(&month_key, &day_key)?;
            let leases = store.list_active(now)?;
            let lease_json: Vec<Value> = leases
                .iter()
                .map(|l| {
                    json!({
                        "id": l.id,
                        "owner": l.owner,
                        "generation": l.generation,
                        "reserved_micro_usd": l.reserved_micro_usd,
                        "expires_boottime_ns": l.expires.boottime_ns,
                        "expires_wall_epoch_secs": l.expires.wall_epoch_secs,
                    })
                })
                .collect();
            Ok(json!({
                "month": month_key,
                "day": day_key,
                "active_lease_count": leases.len(),
                "suspect_unreaped_count": snap.suspect_unreaped_count,
                "active_leases": lease_json,
                "gcs_bucket": gcs_bucket,
                "gcs_prefix": gcs_prefix,
            }))
        }
        Command::Mesh(mesh_cmd) => mesh::execute_mesh(mesh_cmd),
        Command::Capability { .. } => unreachable!(),
    }
}
