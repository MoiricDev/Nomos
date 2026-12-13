//! Structured finding collector and text/JSON renderers for `blade-ctl verify`.

use crate::parse::escape_json;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Online,
    Deferred,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Pass,
    Drift,
    Warn,
}

pub struct Finding {
    pub phase: Phase,
    pub status: Status,
    pub category: &'static str,
    pub name: String,
    pub expected: String,
    pub actual: String,
}

pub struct Report {
    pub findings: Vec<Finding>,
    pub online_pass: usize,
    pub online_drift: usize,
    pub deferred_pass: usize,
    pub deferred_drift: usize,
    pub warn: usize,
}

impl Report {
    pub fn new() -> Self {
        Self {
            findings: Vec::with_capacity(40),
            online_pass: 0,
            online_drift: 0,
            deferred_pass: 0,
            deferred_drift: 0,
            warn: 0,
        }
    }

    pub fn record(
        &mut self,
        phase: Phase,
        status: Status,
        category: &'static str,
        name: impl Into<String>,
        expected: impl Into<String>,
        actual: impl Into<String>,
    ) {
        match (phase, status) {
            (Phase::Online, Status::Pass) => self.online_pass += 1,
            (Phase::Online, Status::Drift) => self.online_drift += 1,
            (Phase::Deferred, Status::Pass) => self.deferred_pass += 1,
            (Phase::Deferred, Status::Drift) => self.deferred_drift += 1,
            (_, Status::Warn) => self.warn += 1,
        }
        self.findings.push(Finding {
            phase,
            status,
            category,
            name: name.into(),
            expected: expected.into(),
            actual: actual.into(),
        });
    }

    pub fn check_eq(
        &mut self,
        phase: Phase,
        category: &'static str,
        name: impl Into<String>,
        expected: &str,
        actual: &str,
    ) {
        let status = if actual == expected {
            Status::Pass
        } else {
            Status::Drift
        };
        self.record(phase, status, category, name, expected, actual);
    }

    pub fn total_drift(&self) -> usize {
        self.online_drift + self.deferred_drift
    }
}

pub fn print_text(report: &Report, include_deferred: bool) {
    let mode = if include_deferred { "all" } else { "online" };
    println!("=== blade-ctl verify --{mode} (fedora-blade) ===");
    let mut last_header = ("", Phase::Online);
    for f in &report.findings {
        if (f.category, f.phase) != last_header {
            let phase_tag = match f.phase {
                Phase::Online => "online",
                Phase::Deferred => "deferred/reboot",
            };
            println!("\n[{}:{}]", phase_tag, f.category);
            last_header = (f.category, f.phase);
        }
        match f.status {
            Status::Pass => println!("  [PASS]  {}={}", f.name, f.actual),
            Status::Drift => println!(
                "  [DRIFT] {} (expected={} actual={})",
                f.name, f.expected, f.actual
            ),
            Status::Warn => println!("  [WARN]  {} ({})", f.name, f.actual),
        }
    }
    println!(
        "\nSummary: ONLINE(pass={} drift={}) DEFERRED(pass={} drift={}) WARN={}",
        report.online_pass,
        report.online_drift,
        report.deferred_pass,
        report.deferred_drift,
        report.warn
    );
}

pub fn print_json(report: &Report, include_deferred: bool) {
    let mut out = String::with_capacity(4096);
    out.push_str("{\"mode\":");
    escape_json(if include_deferred { "all" } else { "online" }, &mut out);
    out.push_str(",\"online_pass\":");
    out.push_str(&report.online_pass.to_string());
    out.push_str(",\"online_drift\":");
    out.push_str(&report.online_drift.to_string());
    out.push_str(",\"deferred_pass\":");
    out.push_str(&report.deferred_pass.to_string());
    out.push_str(",\"deferred_drift\":");
    out.push_str(&report.deferred_drift.to_string());
    out.push_str(",\"warn\":");
    out.push_str(&report.warn.to_string());
    out.push_str(",\"findings\":[");
    for (i, f) in report.findings.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let ph = match f.phase {
            Phase::Online => "online",
            Phase::Deferred => "deferred",
        };
        let st = match f.status {
            Status::Pass => "pass",
            Status::Drift => "drift",
            Status::Warn => "warn",
        };
        out.push_str("{\"phase\":");
        escape_json(ph, &mut out);
        out.push_str(",\"status\":");
        escape_json(st, &mut out);
        out.push_str(",\"category\":");
        escape_json(f.category, &mut out);
        out.push_str(",\"name\":");
        escape_json(&f.name, &mut out);
        out.push_str(",\"expected\":");
        escape_json(&f.expected, &mut out);
        out.push_str(",\"actual\":");
        escape_json(&f.actual, &mut out);
        out.push('}');
    }
    out.push_str("]}");
    println!("{out}");
}
