//! CLI benchmark runner for Study X-42 (`x42_bench run` and `x42_bench longmem-dev`).

use std::path::PathBuf;
use std::{env, fs, process};

use leonardo_verify::bitemporal::benchmark::CohortSplit;
use leonardo_verify::bitemporal::eval::evaluate_split;
use leonardo_verify::bitemporal::longmem::run_longmem_dev;

fn main() {
    if let Err(err) = run() {
        eprintln!("x42_bench error: {err}");
        process::exit(1);
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args().skip(1);
    let sub = args.next().ok_or("usage: x42_bench <run|longmem-dev> ...")?;
    match sub.as_str() {
        "run" => {
            let mut split = None;
            let mut out_dir = None;
            while let Some(flag) = args.next() {
                match flag.as_str() {
                    "--split" => split = Some(args.next().ok_or("missing --split value")?),
                    "--out-dir" => out_dir = Some(PathBuf::from(args.next().ok_or("missing --out-dir value")?)),
                    other => return Err(format!("unknown flag: {other}").into()),
                }
            }
            let sp = match split.as_deref() {
                Some("dev") => CohortSplit::Dev,
                Some("confirm") => CohortSplit::Confirm,
                other => return Err(format!("expected --split dev|confirm, got {other:?}").into()),
            };
            let dir = out_dir.ok_or("missing --out-dir")?;
            fs::create_dir_all(&dir)?;
            let scratch = dir.join("scratch");
            let report = evaluate_split(sp, &scratch)?;
            let _ = fs::remove_dir_all(&scratch);
            let out_json = dir.join("summary.json");
            fs::write(&out_json, serde_json::to_string_pretty(&report)?)?;
            println!(
                "x42_bench split={} elapsed_ms={:.2} barrier12_ok={} foundation_ok={}",
                report.split, report.elapsed_ms, report.barrier12_sql_parity_ok, report.empty_vs_zero_group_parity_ok
            );
            for ep in &report.endpoints {
                println!(
                    "  endpoint={} stream={} kv={}/{} (ctrl={}/{}) graph={}/{} (ctrl={}/{}) tail={:?} delta={:+.2}pp p={:.3e} p95_us=kv:{}/gr:{} max_bytes=r:{}/d:{} parity_err={}",
                    ep.endpoint, ep.stream,
                    ep.kv_primary_correct, ep.primary_n, ep.kv_control_correct, ep.control_n,
                    ep.graph_primary_correct, ep.primary_n, ep.graph_control_correct, ep.control_n,
                    ep.naive_tail_primary_correct, ep.primary_delta_pp, ep.primary_sign_test_p,
                    ep.kv_read_p95_us, ep.graph_read_p95_us,
                    ep.graph_max_read_bytes, ep.graph_max_durable_bytes, ep.parity_failures
                );
            }
        }
        "longmem-dev" => {
            let (mut norm, mut src, mut out) = (None, None, None);
            while let Some(flag) = args.next() {
                match flag.as_str() {
                    "--norm-path" => norm = Some(PathBuf::from(args.next().ok_or("missing --norm-path")?)),
                    "--source-path" => src = Some(PathBuf::from(args.next().ok_or("missing --source-path")?)),
                    "--out" => out = Some(PathBuf::from(args.next().ok_or("missing --out")?)),
                    other => return Err(format!("unknown flag: {other}").into()),
                }
            }
            let report = run_longmem_dev(
                &norm.ok_or("missing --norm-path")?,
                &src.ok_or("missing --source-path")?,
            )?;
            let out_path = out.ok_or("missing --out")?;
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(&out_path, serde_json::to_string_pretty(&report)?)?;
            println!(
                "x42_bench longmem-dev total={} kv_sess={} graph_sess={} kv_all={} graph_all={} kv_span={} graph_span={} win_span={} rel_ord={}/{} no_qd_ord={} tail={} max_read={} max_dur={} | persistent sess={} all={} pref_span={} win_span={} ord={}/{} max_p_dur={} max_p_qidx={} p_arch_turns={}/{} p_arch_bytes={}/{}",
                report.total_cases, report.kv_session_hits, report.graph_session_hits,
                report.kv_all_sessions_hits, report.graph_all_sessions_hits,
                report.kv_answer_span_hits, report.graph_answer_span_hits,
                report.baseline_window_span_hits,
                report.relative_order_preserved, report.relative_order_applicable,
                report.no_qdate_order_preserved, report.naive_4kib_tail_hits,
                report.max_graph_read_bytes, report.max_graph_durable_bytes,
                report.persistent_session_hits, report.persistent_all_sessions_hits,
                report.persistent_prefix_span_hits, report.persistent_window_span_hits,
                report.persistent_relative_order_preserved, report.relative_order_applicable,
                report.max_persistent_durable_index_bytes, report.max_persistent_query_index_bytes_touched,
                report.total_persistent_archive_turns_touched, report.total_legacy_scan_turns,
                report.total_persistent_archive_bytes_touched, report.total_legacy_scan_bytes
            );
        }
        other => return Err(format!("unknown subcommand: {other}").into()),
    }
    Ok(())
}
