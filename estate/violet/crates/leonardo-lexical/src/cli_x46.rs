//! Study X-46 CLI handlers (`VerifyBench48`, `HarvestBarbExperiences`, `PartitionBarbLease`, `ExportX46Eval`).
#![forbid(unsafe_code)]

use std::path::PathBuf;

use anyhow::Result;

use leonardo_lexical::x46_barb::{
    LeasePartitionPolicy, X46EvalExportConfig, audit_bench48_zero_overlap, export_x46_eval,
    harvest_barb_experiences, partition_barb_train_lease_jsonl, verify_bench48_gold_offline,
};

pub fn cmd_verify_bench48(timeout_ms: u64) -> Result<()> {
    let overlap = audit_bench48_zero_overlap()?;
    let gold = verify_bench48_gold_offline(timeout_ms)?;
    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({
            "overlap": overlap,
            "gold": gold,
        }))?
    );
    Ok(())
}

pub fn cmd_harvest_barb_experiences(
    data_root: PathBuf,
    out_dir: PathBuf,
    require_disk: bool,
) -> Result<()> {
    let manifest = harvest_barb_experiences(Some(data_root.as_path()), &out_dir, require_disk)?;
    println!("{}", serde_json::to_string_pretty(&manifest)?);
    Ok(())
}

pub fn cmd_partition_barb_lease(
    input_jsonl: PathBuf,
    out_path: PathBuf,
    allow_empty_strata: bool,
) -> Result<()> {
    let policy = LeasePartitionPolicy {
        allow_empty_strata,
        ..LeasePartitionPolicy::default()
    };
    let lease = partition_barb_train_lease_jsonl(&input_jsonl, &out_path, &policy)?;
    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({
            "schema": lease.schema,
            "total_records": lease.total_records,
            "total_components": lease.total_components,
            "strata": lease.strata,
            "disjointness_audit": lease.disjointness_audit,
            "overlap_audit": lease.overlap_audit,
            "out": out_path.display().to_string(),
        }))?
    );
    Ok(())
}

pub fn cmd_export_x46_eval(out_dir: PathBuf, skip_rustc_gold: bool) -> Result<()> {
    let cfg = X46EvalExportConfig {
        verify_bench48_gold: !skip_rustc_gold,
        ..X46EvalExportConfig::default()
    };
    let manifest = export_x46_eval(&out_dir, &cfg)?;
    println!("{}", serde_json::to_string_pretty(&manifest)?);
    Ok(())
}

#[derive(clap::Subcommand)]
pub enum X46bCmd {
    /// Generate, run 100% typed_obs + Z3/Varisat parity sanity, and seal N=1,024 + 384 X-17 panels.
    SealCustodian {
        #[arg(long, default_value = "/data/violet/x47-custodian")]
        out_dir: PathBuf,
    },
    /// Scan train_experiences_v0.jsonl against excluded X-46 splits, ARC-AGI-1/2, HLE, and Custodian1024.
    AuditOverlap {
        #[arg(
            long,
            default_value = "/data/violet/barb-experiences-v0/train_experiences_v0.jsonl"
        )]
        train_jsonl: PathBuf,
        #[arg(long, default_value = "/data/violet/x48-staging/arc")]
        arc_dir: PathBuf,
        #[arg(
            long,
            default_value = "/data/violet/x48-staging/hle_staging_receipt.json"
        )]
        hle_receipt: PathBuf,
        #[arg(long, default_value = "/data/violet/x47-custodian")]
        custodian_dir: PathBuf,
        #[arg(
            long,
            default_value = "/data/violet/x46b-runs/custodian_overlap_attestation.json"
        )]
        out: PathBuf,
    },
}

pub fn cmd_x46b(cmd: X46bCmd) -> Result<()> {
    match cmd {
        X46bCmd::SealCustodian { out_dir } => {
            let rec = leonardo_lexical::x46_barb::custodian_seal::seal_x47_custodian(&out_dir)?;
            println!("{}", serde_json::to_string_pretty(&rec)?);
            Ok(())
        }
        X46bCmd::AuditOverlap {
            train_jsonl,
            arc_dir,
            hle_receipt,
            custodian_dir,
            out,
        } => {
            let att = leonardo_lexical::x46_barb::custodian_audit::run_custodian_overlap_audit(
                &train_jsonl,
                &arc_dir,
                &hle_receipt,
                &custodian_dir,
                &out,
            )?;
            println!("{}", serde_json::to_string_pretty(&att)?);
            Ok(())
        }
    }
}
