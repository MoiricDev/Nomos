#![forbid(unsafe_code)]

mod fsm;
mod gcp;
mod ledger;
mod render;
mod scope;

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use fsm::{
    BudgetDecision, Event, Profile, SCHEMA_VERSION, State, cost_micro_usd, evaluate_admission,
    parse_proc_uptime_ns, transition, utc_calendar_from_epoch,
};
use gcp::{CloudFinding, DEFAULT_PROJECT, DEFAULT_ZONE, LeaseAuditSummary, build_launch_args, run_live_audit};
use ledger::{default_ledger_path, migrate_v2, read_active_leases, read_budget_snapshot};
use render::{fmt_usd, print_budget_text, render_audit_json, render_budget_json, worker_bootstrap_script};
use scope::{is_valid_job_id, is_valid_project_id, is_valid_zone};

fn usage() -> ExitCode {
    eprintln!(
        "Usage:\n  \
         offload-port budget [--profile <build-cuda|build-fast|mem-quant>] [--mins <N>] [--json] [--ledger <path>]\n  \
         offload-port audit [--project <id>] [--json] [--ledger <path>]\n  \
         offload-port plan-launch --job-id <id> --profile <p> [--mins <N>] [--project <id>] [--zone <z>] [--ledger <path>]\n  \
         offload-port verify-fsm\n  \
         offload-port migrate [--ledger <path>]"
    );
    ExitCode::from(2)
}

fn now_utc_calendar() -> Result<(String, u32, i64), String> {
    let dur = SystemTime::now().duration_since(UNIX_EPOCH).map_err(|e| format!("clock before UNIX_EPOCH: {e}"))?;
    Ok(utc_calendar_from_epoch(dur.as_secs() as i64))
}

fn now_mono_ns() -> Result<u64, String> {
    let raw = fs::read_to_string("/proc/uptime")
        .map_err(|e| format!("failed reading /proc/uptime: {e}"))?;
    parse_proc_uptime_ns(&raw).ok_or_else(|| format!("invalid /proc/uptime: {raw:?}"))
}

fn cmd_budget(args: &[String]) -> ExitCode {
    let mut profile = Profile::BuildCuda;
    let mut mins: Option<u64> = None;
    let mut json = false;
    let mut ledger_path = default_ledger_path();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => { json = true; i += 1; }
            "--profile" => {
                let Some(p) = args.get(i + 1).and_then(|s| Profile::parse(s)) else { return usage(); };
                profile = p; i += 2;
            }
            "--mins" => {
                let Some(m) = args.get(i + 1).and_then(|s| s.parse::<u64>().ok()).filter(|&m| m > 0) else { return usage(); };
                mins = Some(m); i += 2;
            }
            "--ledger" => {
                let Some(p) = args.get(i + 1) else { return usage(); };
                ledger_path = PathBuf::from(p); i += 2;
            }
            other => { eprintln!("error: unknown flag: {other}"); return usage(); }
        }
    }

    let run_mins = mins.unwrap_or_else(|| profile.default_mins());
    if run_mins > profile.hard_cap_mins() {
        eprintln!("error: --mins {run_mins} exceeds {} hard cap ({}m)", profile.as_str(), profile.hard_cap_mins());
        return ExitCode::from(2);
    }

    let (month_key, day, day_start) = match now_utc_calendar() {
        Ok(c) => c,
        Err(e) => { eprintln!("error: {e}"); return ExitCode::from(1); }
    };
    let snap = match read_budget_snapshot(&ledger_path, &month_key, day_start) {
        Ok(s) => s,
        Err(e) => { eprintln!("error: {e}"); return ExitCode::from(1); }
    };
    let worst = cost_micro_usd(profile, run_mins * 60);
    let decision = evaluate_admission(&snap, worst, day);

    if json {
        println!("{}", render_budget_json(&month_key, day, profile, run_mins, &snap, worst, &decision));
    } else {
        print_budget_text(&month_key, day, profile, run_mins, &snap, worst, &decision);
    }

    match decision {
        BudgetDecision::Admit { .. } => ExitCode::SUCCESS,
        BudgetDecision::Reject(_) => ExitCode::from(1),
    }
}

fn cmd_audit(args: &[String]) -> ExitCode {
    let mut project = DEFAULT_PROJECT.to_string();
    let mut json = false;
    let mut ledger_path = default_ledger_path();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => { json = true; i += 1; }
            "--project" => { let Some(p) = args.get(i + 1) else { return usage(); }; project = p.clone(); i += 2; }
            "--ledger" => { let Some(p) = args.get(i + 1) else { return usage(); }; ledger_path = PathBuf::from(p); i += 2; }
            other => { eprintln!("error: unknown flag: {other}"); return usage(); }
        }
    }
    if !is_valid_project_id(&project) {
        eprintln!("error: invalid --project '{project}'");
        return ExitCode::from(2);
    }

    let mono_ns = match now_mono_ns() {
        Ok(n) => n,
        Err(e) => { eprintln!("error: {e}"); return ExitCode::from(1); }
    };
    let leases = match read_active_leases(&ledger_path) {
        Ok(l) => l,
        Err(e) => { eprintln!("error: {e}"); return ExitCode::from(1); }
    };

    let mut summary = LeaseAuditSummary { active_leases: leases.len() as u64, ..Default::default() };
    for (jid, state, lease) in &leases {
        let name = format!("offload-{jid}");
        let pid_alive = Path::new(&format!("/proc/{}", lease.owner_pid)).exists();
        let stale = lease.is_stale(mono_ns, pid_alive);
        if stale {
            summary.stale_leases += 1;
            summary.findings.push(CloudFinding {
                severity: "DRIFT", resource_type: "lease", name: name.clone(),
                detail: format!("stale lease (state={state:?}, owner_pid={}, generation={})", lease.owner_pid, lease.generation),
            });
        }
        if *state == State::SuspectUnreaped {
            summary.suspect_leases += 1;
            summary.findings.push(CloudFinding {
                severity: "DRIFT", resource_type: "lease", name,
                detail: format!("unresolved SUSPECT_UNREAPED lease (owner_pid={}, generation={})", lease.owner_pid, lease.generation),
            });
        } else if !stale && state.is_cloud_bearing() {
            summary.healthy_cloud_names.insert(name);
        }
    }

    let report = match run_live_audit(&project, summary) {
        Ok(r) => r,
        Err(e) => { eprintln!("error: {e}"); return ExitCode::from(1); }
    };

    if json {
        println!("{}", render_audit_json(&report));
    } else {
        println!("=== offload-port audit (project={}) ===", report.project);
        println!(
            "  active_leases={} stale_leases={} suspect_leases={} scoped_orphans={} audit_warns={} bucket_bytes={}",
            report.active_leases, report.stale_leases, report.suspect_leases, report.scoped_orphans, report.audit_warns,
            report.bucket_bytes.map_or_else(|| "unknown".into(), |b| b.to_string())
        );
        for f in &report.findings {
            println!("  [{}] {}: {} ({})", f.severity, f.resource_type, f.name, f.detail);
        }
    }

    if report.scoped_orphans > 0 || report.stale_leases > 0 || report.suspect_leases > 0 { ExitCode::from(1) } else { ExitCode::SUCCESS }
}

fn cmd_plan_launch(args: &[String]) -> ExitCode {
    let mut job_id: Option<String> = None;
    let mut profile: Option<Profile> = None;
    let mut mins: Option<u64> = None;
    let mut project = DEFAULT_PROJECT.to_string();
    let mut zone = DEFAULT_ZONE.to_string();
    let mut ledger_path = default_ledger_path();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--job-id" => { let Some(v) = args.get(i + 1) else { return usage(); }; job_id = Some(v.clone()); i += 2; }
            "--profile" => { let Some(p) = args.get(i + 1).and_then(|s| Profile::parse(s)) else { return usage(); }; profile = Some(p); i += 2; }
            "--mins" => { let Some(m) = args.get(i + 1).and_then(|s| s.parse().ok()).filter(|&m| m > 0) else { return usage(); }; mins = Some(m); i += 2; }
            "--project" => { let Some(v) = args.get(i + 1) else { return usage(); }; project = v.clone(); i += 2; }
            "--zone" => { let Some(v) = args.get(i + 1) else { return usage(); }; zone = v.clone(); i += 2; }
            "--ledger" => { let Some(v) = args.get(i + 1) else { return usage(); }; ledger_path = PathBuf::from(v); i += 2; }
            other => { eprintln!("error: unknown flag: {other}"); return usage(); }
        }
    }

    let (Some(jid), Some(prof)) = (job_id, profile) else { return usage(); };
    if !is_valid_job_id(&jid) || !is_valid_project_id(&project) || !is_valid_zone(&zone) {
        eprintln!("error: invalid --job-id, --project, or --zone");
        return ExitCode::from(2);
    }
    let run_mins = mins.unwrap_or_else(|| prof.default_mins());
    if run_mins > prof.hard_cap_mins() {
        eprintln!("error: --mins {run_mins} exceeds {} cap ({}m)", prof.as_str(), prof.hard_cap_mins());
        return ExitCode::from(2);
    }

    let (month_key, day, day_start) = match now_utc_calendar() {
        Ok(c) => c,
        Err(e) => { eprintln!("error: {e}"); return ExitCode::from(1); }
    };
    let snap = match read_budget_snapshot(&ledger_path, &month_key, day_start) {
        Ok(s) => s,
        Err(e) => { eprintln!("error: {e}"); return ExitCode::from(1); }
    };
    let worst = cost_micro_usd(prof, run_mins * 60);
    if let BudgetDecision::Reject(reason) = evaluate_admission(&snap, worst, day) {
        eprintln!("REJECTED by budget gate: {reason}");
        return ExitCode::from(1);
    }
    let Ok(State::Admitted) = transition(State::Init, Event::BudgetAdmitted, 0) else {
        return ExitCode::from(1);
    };

    let argv = build_launch_args(&project, &zone, &jid, prof, run_mins);
    println!("# FSM State: INIT -> ADMITTED (worst-case {})", fmt_usd(worst));
    println!("{}\n", argv.join(" \\\n  "));
    println!("# Worker Bootstrap Template:\n{}", worker_bootstrap_script(&project, run_mins));
    ExitCode::SUCCESS
}

/// Self-verifies all 20 legal FSM transitions and illegal terminal-state rejections.
fn cmd_verify_fsm() -> ExitCode {
    use Event as E;
    use State as S;
    let legal = [
        (S::Init, E::BudgetAdmitted, 0, S::Admitted), (S::Admitted, E::CreateOk, 0, S::Provisioning),
        (S::Admitted, E::CreateErrorOrTimeout, 0, S::Teardown), (S::Admitted, E::LeaseExpired, 0, S::Teardown),
        (S::Provisioning, E::SshReadyAndKeyLoaded, 0, S::Running),
        (S::Provisioning, E::ProvisionTimeoutOrError, 0, S::Teardown), (S::Provisioning, E::LeaseExpired, 0, S::Teardown),
        (S::Running, E::JobExited, 0, S::DrainingCache), (S::Running, E::WallTimeout, 0, S::DrainingCache),
        (S::Running, E::PreemptedDeadOrUnreachable, 0, S::Teardown), (S::Running, E::LeaseExpired, 0, S::Teardown),
        (S::DrainingCache, E::DrainComplete, 0, S::Teardown), (S::DrainingCache, E::DrainTimeoutOrLost, 0, S::Teardown),
        (S::DrainingCache, E::PreemptedDeadOrUnreachable, 0, S::Teardown), (S::DrainingCache, E::LeaseExpired, 0, S::Teardown),
        (S::Teardown, E::TeardownVerifiedGone, 0, S::VerifiedReaped),
        (S::Teardown, E::TeardownRetryFailed, 0, S::Teardown), (S::Teardown, E::TeardownRetryFailed, 2, S::SuspectUnreaped),
        (S::SuspectUnreaped, E::ReconcilerVerifiedGone, 0, S::VerifiedReaped),
        (S::VerifiedReaped, E::LedgerReconciled, 0, S::Archived),
    ];
    for (from, ev, retries, expected) in legal {
        if transition(from, ev, retries) != Ok(expected) {
            eprintln!("FSM legal edge failed: ({from:?}, {ev:?}, {retries})");
            return ExitCode::from(1);
        }
    }
    let illegal = [
        (S::Init, E::JobExited), (S::Archived, E::BudgetAdmitted),
        (S::Archived, E::LeaseExpired), (S::SuspectUnreaped, E::BudgetAdmitted),
    ];
    for (from, ev) in illegal {
        if transition(from, ev, 0).is_ok() {
            eprintln!("FSM illegal edge accepted: ({from:?}, {ev:?})");
            return ExitCode::from(1);
        }
    }
    println!("FSM v{SCHEMA_VERSION} self-check OK ({} legal + {} illegal edges verified)", legal.len(), illegal.len());
    ExitCode::SUCCESS
}

fn cmd_migrate(args: &[String]) -> ExitCode {
    let mut ledger_path = default_ledger_path();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--ledger" => { let Some(p) = args.get(i + 1) else { return usage(); }; ledger_path = PathBuf::from(p); i += 2; }
            other => { eprintln!("error: unknown flag: {other}"); return usage(); }
        }
    }
    match migrate_v2(&ledger_path) {
        Ok(()) => { println!("Ledger migrated cleanly to schema_version={SCHEMA_VERSION}: {}", ledger_path.display()); ExitCode::SUCCESS }
        Err(e) => { eprintln!("error: {e}"); ExitCode::from(1) }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let Some(cmd) = args.first().map(String::as_str) else { return usage(); };
    let rest = &args[1..];
    match cmd {
        "budget" => cmd_budget(rest),
        "audit" => cmd_audit(rest),
        "plan-launch" => cmd_plan_launch(rest),
        "verify-fsm" => if rest.is_empty() { cmd_verify_fsm() } else { usage() },
        "migrate" => cmd_migrate(rest),
        other => { eprintln!("error: unknown subcommand: {other}"); usage() }
    }
}
