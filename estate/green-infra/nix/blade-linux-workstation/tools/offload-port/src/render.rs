//! Worker bootstrap generator and RFC 8259 JSON / text renderers for `offload-port`.

use std::fmt::Write as _;

use crate::fsm::{
    BudgetDecision, BudgetSnapshot, DAILY_REF_CAP_MICRO_USD, DRAIN_MAX_SECS,
    MONTHLY_HARD_CAP_MICRO_USD, MONTHLY_SOFT_CAP_MICRO_USD, Profile, SCHEMA_VERSION,
};
use crate::gcp::{AuditReport, DEFAULT_BUCKET};

pub fn fmt_usd(micro_usd: u64) -> String {
    format!(
        "${}.{:04}",
        micro_usd / 1_000_000,
        (micro_usd % 1_000_000) / 100
    )
}

/// Emits concrete POSIX `sh` worker bootstrap: hard deadman timer, idempotent `0400` tmpfs signing key,
/// native GCS `sccache`, bounded preemption drain trap, and `.nar.zst`-before-`.narinfo` upload.
pub fn worker_bootstrap_script(project: &str, max_run_mins: u64) -> String {
    let shutdown_mins = max_run_mins + 5;
    format!(
        "#!/bin/sh\n\
         set -eu\n\
         \n\
         # 1. Fail-closed on-VM deadman fuse (mirrors GCP maxRunDuration+DELETE)\n\
         systemd-run --on-active={shutdown_mins}m /sbin/poweroff\n\
         \n\
         # 2. Ephemeral 0400 tmpfs directory for Nix signing key (idempotent, never persisted to disk)\n\
         install -d -m 0700 /run/offload-secrets\n\
         rm -f /run/offload-secrets/nix-signing.key\n\
         (umask 0377 && gcloud secrets versions access latest --project={project} --secret=moiric-offload-nix-signing-key --quiet > /run/offload-secrets/nix-signing.key)\n\
         chmod 0400 /run/offload-secrets/nix-signing.key\n\
         \n\
         # 3. Native GCS sccache backend (NEVER gcsfuse; $0.00/GB intra-region us-central1)\n\
         export SCCACHE_GCS_BUCKET={DEFAULT_BUCKET}\n\
         export SCCACHE_GCS_KEY_PREFIX=sccache/\n\
         export SCCACHE_GCS_RW_MODE=READ_WRITE\n\
         \n\
         # 4. Bounded preemption/exit drain trap (<= {DRAIN_MAX_SECS}s)\n\
         drain_cache() {{\n\
           timeout {DRAIN_MAX_SECS}s sccache --stop-server >/dev/null 2>&1 || true\n\
           rm -f /run/offload-secrets/nix-signing.key\n\
         }}\n\
         trap drain_cache EXIT INT TERM\n\
         \n\
         # 5. Atomic Nix NAR publisher: upload *.nar.zst payloads BEFORE *.narinfo manifests\n\
         publish_nar_dir() {{\n\
           nar_dir=\"$1\"\n\
           gcloud storage cp \"$nar_dir\"/nar/*.nar.zst \"gs://{DEFAULT_BUCKET}/nix/nar/\" --quiet\n\
           gcloud storage cp \"$nar_dir\"/*.narinfo \"gs://{DEFAULT_BUCKET}/nix/\" --quiet\n\
         }}\n"
    )
}

pub fn escape_json(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

pub fn render_budget_json(
    month_key: &str,
    day: u32,
    profile: Profile,
    run_mins: u64,
    snap: &BudgetSnapshot,
    worst: u64,
    decision: &BudgetDecision,
) -> String {
    let mut out = String::with_capacity(512);
    let _ = write!(out, "{{\"schema_version\":{SCHEMA_VERSION},\"month\":");
    escape_json(month_key, &mut out);
    let _ = write!(out, ",\"day\":{day},\"profile\":");
    escape_json(profile.as_str(), &mut out);
    let _ = write!(
        out,
        ",\"mins\":{run_mins},\"fixed_overhead_micro_usd\":{},\"month_spot_spent_micro_usd\":{},\"month_reserved_micro_usd\":{},\"today_spent_micro_usd\":{},\"today_reserved_micro_usd\":{},\"active_lease_count\":{},\"suspect_unreaped_count\":{},\"worst_case_micro_usd\":{worst}",
        snap.fixed_overhead_micro_usd,
        snap.month_spot_spent_micro_usd,
        snap.month_reserved_micro_usd,
        snap.today_spent_micro_usd,
        snap.today_reserved_micro_usd,
        snap.active_lease_count,
        snap.suspect_unreaped_count
    );
    match *decision {
        BudgetDecision::Admit {
            projected_month_end_micro_usd,
            remaining_soft_headroom_micro_usd,
            ..
        } => {
            let _ = write!(
                out,
                ",\"admitted\":true,\"projected_month_end_micro_usd\":{projected_month_end_micro_usd},\"remaining_soft_headroom_micro_usd\":{remaining_soft_headroom_micro_usd},\"reject_reason\":\"\"}}"
            );
        }
        BudgetDecision::Reject(reason) => {
            out.push_str(",\"admitted\":false,\"projected_month_end_micro_usd\":null,\"remaining_soft_headroom_micro_usd\":null,\"reject_reason\":");
            escape_json(reason, &mut out);
            out.push('}');
        }
    }
    out
}

pub fn print_budget_text(
    month_key: &str,
    day: u32,
    profile: Profile,
    run_mins: u64,
    snap: &BudgetSnapshot,
    worst: u64,
    decision: &BudgetDecision,
) {
    println!("=== offload-port budget ({month_key}, day {day}) ===");
    println!(
        "  Caps:           hard {} | soft {} | daily ref {}",
        fmt_usd(MONTHLY_HARD_CAP_MICRO_USD),
        fmt_usd(MONTHLY_SOFT_CAP_MICRO_USD),
        fmt_usd(DAILY_REF_CAP_MICRO_USD)
    );
    println!("  Fixed overhead: {}", fmt_usd(snap.fixed_overhead_micro_usd));
    println!(
        "  Month Spot:     {} (+ {} reserved, {} active leases, {} suspect)",
        fmt_usd(snap.month_spot_spent_micro_usd),
        fmt_usd(snap.month_reserved_micro_usd),
        snap.active_lease_count,
        snap.suspect_unreaped_count
    );
    println!("  Today Spot:     {}", fmt_usd(snap.today_spent_micro_usd));
    println!(
        "  Candidate job:  {} ({}, {}m) -> worst-case {}",
        profile.as_str(),
        profile.machine_type(),
        run_mins,
        fmt_usd(worst)
    );
    match *decision {
        BudgetDecision::Admit {
            projected_month_end_micro_usd,
            remaining_soft_headroom_micro_usd,
            ..
        } => println!(
            "  Decision:       ADMIT (projected month-end {}, soft headroom {})",
            fmt_usd(projected_month_end_micro_usd),
            fmt_usd(remaining_soft_headroom_micro_usd)
        ),
        BudgetDecision::Reject(reason) => println!("  Decision:       REJECT ({reason})"),
    }
}

pub fn render_audit_json(r: &AuditReport) -> String {
    let mut out = String::with_capacity(1024);
    let _ = write!(out, "{{\"schema_version\":{SCHEMA_VERSION},\"project\":");
    escape_json(&r.project, &mut out);
    let _ = write!(
        out,
        ",\"active_leases\":{},\"stale_leases\":{},\"suspect_leases\":{},\"scoped_orphans\":{},\"audit_warns\":{},\"bucket_bytes\":",
        r.active_leases, r.stale_leases, r.suspect_leases, r.scoped_orphans, r.audit_warns
    );
    match r.bucket_bytes {
        Some(b) => out.push_str(&b.to_string()),
        None => out.push_str("null"),
    }
    out.push_str(",\"findings\":[");
    for (i, f) in r.findings.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("{\"severity\":");
        escape_json(f.severity, &mut out);
        out.push_str(",\"type\":");
        escape_json(f.resource_type, &mut out);
        out.push_str(",\"name\":");
        escape_json(&f.name, &mut out);
        out.push_str(",\"detail\":");
        escape_json(&f.detail, &mut out);
        out.push('}');
    }
    out.push_str("]}");
    out
}
