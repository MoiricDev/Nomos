#![forbid(unsafe_code)]

mod workloads_core;
mod workloads_state;
mod workloads_ui;

use std::hint::black_box;
use std::time::Instant;

#[derive(Debug, Clone)]
pub struct BenchRow {
    pub name: &'static str,
    pub iters: usize,
    pub min_ns: u64,
    pub p50_ns: u64,
    pub p95_ns: u64,
    pub mean_ns: u64,
    pub notes: String,
    pub rss_mib: f64,
}

impl BenchRow {
    pub fn with_notes(mut self, notes: impl Into<String>) -> Self {
        self.notes = notes.into();
        self
    }
}

pub fn gbps(bytes: f64, ns: u64) -> f64 {
    (bytes * 8.0) / (ns.max(1) as f64)
}

pub fn measure<F>(name: &'static str, warmup: usize, iters: usize, mut f: F) -> BenchRow
where
    F: FnMut(usize),
{
    for i in 0..warmup {
        f(i);
        black_box(());
    }
    let mut samples = Vec::with_capacity(iters);
    let mut total_ns: u128 = 0;
    for i in 0..iters {
        let t0 = Instant::now();
        f(warmup + i);
        black_box(());
        let dt = t0.elapsed().as_nanos() as u64;
        samples.push(dt);
        total_ns += u128::from(dt);
    }
    samples.sort_unstable();
    let min_ns = samples.first().copied().unwrap_or(0);
    let p50_ns = samples[samples.len() / 2];
    let p95_idx = ((samples.len() * 95) / 100).min(samples.len().saturating_sub(1));
    let p95_ns = samples[p95_idx];
    let mean_ns = (total_ns / (iters.max(1) as u128)) as u64;
    let (rss_kib, _) = read_proc_mem_kib();
    BenchRow {
        name,
        iters,
        min_ns,
        p50_ns,
        p95_ns,
        mean_ns,
        notes: String::new(),
        rss_mib: rss_kib as f64 / 1024.0,
    }
}

pub fn read_proc_mem_kib() -> (u64, u64) {
    let Ok(text) = std::fs::read_to_string("/proc/self/status") else {
        return (0, 0);
    };
    let mut rss = 0u64;
    let mut hwm = 0u64;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("VmRSS:") {
            rss = parse_kib(rest);
        } else if let Some(rest) = line.strip_prefix("VmHWM:") {
            hwm = parse_kib(rest);
        }
    }
    (rss, hwm)
}

fn parse_kib(raw: &str) -> u64 {
    raw.split_whitespace()
        .next()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0)
}

fn fmt_dur(ns: u64) -> String {
    if ns >= 1_000_000 {
        format!("{:.2}ms", ns as f64 / 1_000_000.0)
    } else if ns >= 1_000 {
        format!("{:.2}us", ns as f64 / 1_000.0)
    } else {
        format!("{ns}ns")
    }
}

fn print_table(rows: &[BenchRow]) {
    println!(
        "{:<34} {:>6} {:>9} {:>9} {:>9} {:>9} {:>7}  Throughput / Notes",
        "Benchmark", "Iters", "Min", "p50", "p95", "Mean", "RSS_MiB"
    );
    println!("{}", "-".repeat(118));
    for r in rows {
        println!(
            "{:<34} {:>6} {:>9} {:>9} {:>9} {:>9} {:>7.1}  {}",
            r.name,
            r.iters,
            fmt_dur(r.min_ns),
            fmt_dur(r.p50_ns),
            fmt_dur(r.p95_ns),
            fmt_dur(r.mean_ns),
            r.rss_mib,
            r.notes
        );
    }
}

fn main() {
    let mut only = String::from("all");
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--only"
            && let Some(val) = args.next()
        {
            only = val;
        }
    }

    let mut rows = Vec::new();
    let run_sec = |s: &str| only == "all" || only == s;

    if run_sec("core") {
        rows.extend(workloads_core::bench_core());
    }
    if run_sec("crypto") {
        rows.extend(workloads_core::bench_crypto());
    }
    if run_sec("reconciler") {
        rows.extend(workloads_state::bench_reconciler());
    }
    if run_sec("drive") {
        rows.extend(workloads_state::bench_drive());
    }
    if run_sec("iso") {
        rows.extend(workloads_ui::bench_iso());
    }
    if run_sec("ui") {
        rows.extend(workloads_ui::bench_ui());
    }
    if run_sec("live") {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("tokio runtime");
        rows.extend(rt.block_on(workloads_ui::bench_live()));
    }

    print_table(&rows);
    let (rss_kib, hwm_kib) = read_proc_mem_kib();
    println!(
        "\nProcess memory: current VmRSS = {:.2} MiB ({rss_kib} KiB), peak VmHWM = {:.2} MiB ({hwm_kib} KiB)",
        rss_kib as f64 / 1024.0,
        hwm_kib as f64 / 1024.0
    );
}
