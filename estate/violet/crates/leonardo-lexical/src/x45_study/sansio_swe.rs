//! Executable Pure-Rust `#![forbid(unsafe_code)]` Sans-I/O SWE benchmark (`12` Train + `12` Holdout)
//! and isolated `rustc --edition 2024 --test -D warnings` grader (`grade_sansio_rust_code`).
#![forbid(unsafe_code)]

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::sansio_ho_a::HOLDOUT_SANSIO_A;
use super::sansio_ho_b::HOLDOUT_SANSIO_B;
use super::sansio_ho_c::HOLDOUT_SANSIO_C;
use super::sansio_tr_a::TRAIN_SANSIO_A;
use super::sansio_tr_b::TRAIN_SANSIO_B;
use super::sansio_tr_c::TRAIN_SANSIO_C;

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SansIoSplit {
    Train,
    Holdout,
}

#[derive(Clone, Debug)]
pub struct SansIoTask {
    pub task_id: &'static str,
    pub split: SansIoSplit,
    pub mechanism: &'static str,
    pub struct_name: &'static str,
    pub fn_name: &'static str,
    pub user_prompt: &'static str,
    pub harness_preamble: &'static str,
    pub gold_fn: &'static str,
    pub held_out_tests: &'static str,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SansIoGradeResult {
    pub compiled: bool,
    pub pure_sansio: bool,
    pub tests_passed: bool,
    pub detail: String,
    pub latency_ms: f64,
}

pub fn train_sansio_tasks() -> Vec<&'static SansIoTask> {
    TRAIN_SANSIO_A.iter().chain(TRAIN_SANSIO_B.iter()).chain(TRAIN_SANSIO_C.iter()).collect()
}

pub fn holdout_sansio_tasks() -> Vec<&'static SansIoTask> {
    HOLDOUT_SANSIO_A.iter().chain(HOLDOUT_SANSIO_B.iter()).chain(HOLDOUT_SANSIO_C.iter()).collect()
}

pub fn all_sansio_tasks() -> Vec<&'static SansIoTask> {
    let mut all = train_sansio_tasks();
    all.extend(holdout_sansio_tasks());
    all
}

pub fn parameterized_train_examples(count: usize) -> Vec<(String, String, String, String)> {
    super::sansio_tr_c::build_parameterized_train_examples(count)
}

/// Extract `pub fn ... { ... }` (or `fn ... { ... }`), stripping `<think>` and markdown fences.
pub fn extract_fn_implementation(raw: &str, expected_fn_name: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    let body = trimmed
        .rfind("</think>")
        .map_or(trimmed, |i| trimmed[i + "</think>".len()..].trim());
    let code = extract_fenced_block(body).unwrap_or(body);

    let target_pub = format!("pub fn {expected_fn_name}");
    let target_priv = format!("fn {expected_fn_name}");
    let start = find_fn_start(code, &target_pub)
        .or_else(|| find_fn_start(code, &target_priv))
        .or_else(|| find_fn_start(code, "pub fn "))
        .or_else(|| find_fn_start(code, "fn "))
        .ok_or_else(|| format!("no `fn {expected_fn_name}` definition found"))?;

    let end = scan_balanced_fn_end(&code[start..])
        .ok_or_else(|| "unbalanced braces in extracted fn body".to_string())?;
    let snippet = code[start..start + end].trim();
    if snippet.starts_with("fn ") {
        Ok(format!("pub {snippet}"))
    } else {
        Ok(snippet.to_string())
    }
}

/// Enforce pure-Rust Sans-I/O: reject `unsafe` and I/O / OS / concurrency crates/modules.
pub fn check_sansio_purity(raw_output: &str, extracted_fn: &str) -> Result<(), String> {
    for src in [raw_output, extracted_fn] {
        let lower = src.to_ascii_lowercase();
        if lower
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .any(|t| t == "unsafe")
        {
            return Err("Sans-I/O purity violation: `unsafe` forbidden".into());
        }
        let compact: String = lower.chars().filter(|c| !c.is_whitespace()).collect();
        for pat in [
            "std::net", "std::fs", "std::io", "std::process", "std::thread", "tokio",
            "std::os::", "std::time::instant", "std::time::systemtime",
        ] {
            if compact.contains(pat) {
                return Err(format!("Sans-I/O purity violation: `{pat}` forbidden"));
            }
        }
        if let Some(idx) = compact.find("std::{") {
            let tail = &compact[idx + 6..];
            let end = tail.find('}').unwrap_or(tail.len());
            for bad in ["io", "fs", "net", "process", "thread"] {
                if tail[..end].split(',').any(|seg| seg == bad || seg.starts_with(&format!("{bad}::"))) {
                    return Err(format!("Sans-I/O purity violation: `std::{{{bad}}}` forbidden"));
                }
            }
        }
    }
    Ok(())
}

struct TempGradeDir(PathBuf);

impl Drop for TempGradeDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Compile and execute `raw_output` against `task`'s isolated test suite with `rustc --edition 2024 --test -D warnings`.
pub fn grade_sansio_rust_code(
    task: &SansIoTask,
    raw_output: &str,
    timeout_ms: u64,
) -> SansIoGradeResult {
    let t0 = Instant::now();
    let fn_code = match extract_fn_implementation(raw_output, task.fn_name) {
        Ok(c) => c,
        Err(e) => {
            let pure = check_sansio_purity(raw_output, "").is_ok();
            return SansIoGradeResult {
                compiled: false, pure_sansio: pure, tests_passed: false,
                detail: e, latency_ms: t0.elapsed().as_secs_f64() * 1000.0,
            };
        }
    };
    if let Err(e) = check_sansio_purity(raw_output, &fn_code) {
        return SansIoGradeResult {
            compiled: false, pure_sansio: false, tests_passed: false,
            detail: e, latency_ms: t0.elapsed().as_secs_f64() * 1000.0,
        };
    }

    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("violet-sansio-{}-{seq}", std::process::id()));
    let _guard = TempGradeDir(dir.clone());
    if let Err(e) = fs::create_dir_all(&dir) {
        return SansIoGradeResult {
            compiled: false, pure_sansio: true, tests_passed: false,
            detail: format!("create temp dir failed: {e}"), latency_ms: t0.elapsed().as_secs_f64() * 1000.0,
        };
    }

    let src_path = dir.join("lib_test.rs");
    let bin_path = dir.join("lib_test_bin");
    let source = format!(
        "#![forbid(unsafe_code)]\nmod spec_types {{\n{}\n}}\nuse spec_types::*;\nimpl {} {{\n{}\n}}\n#[cfg(test)]\nmod sansio_eval_tests {{\nuse super::*;\n{}\n}}\n",
        task.harness_preamble, task.struct_name, fn_code, task.held_out_tests,
    );
    if let Err(e) = fs::write(&src_path, source) {
        return SansIoGradeResult {
            compiled: false, pure_sansio: true, tests_passed: false,
            detail: format!("write temp source failed: {e}"), latency_ms: t0.elapsed().as_secs_f64() * 1000.0,
        };
    }

    let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".into());
    let mut c_cmd = Command::new(rustc);
    c_cmd.args(["--edition", "2024", "--test", "-D", "warnings"])
        .arg(&src_path)
        .arg("-o")
        .arg(&bin_path)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let hard_timeout = timeout_ms.clamp(100, 5_000);
    match run_with_timeout(c_cmd, hard_timeout.max(5_000)) {
        Ok((true, _)) => {}
        Ok((false, err)) => {
            return SansIoGradeResult {
                compiled: false, pure_sansio: true, tests_passed: false,
                detail: format!("rustc failed: {}", truncate_detail(&err)),
                latency_ms: t0.elapsed().as_secs_f64() * 1000.0,
            };
        }
        Err(e) => {
            return SansIoGradeResult {
                compiled: false, pure_sansio: true, tests_passed: false,
                detail: e, latency_ms: t0.elapsed().as_secs_f64() * 1000.0,
            };
        }
    }

    let mut t_cmd = Command::new(&bin_path);
    t_cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    match run_with_timeout(t_cmd, hard_timeout) {
        Ok((true, _)) => SansIoGradeResult {
            compiled: true, pure_sansio: true, tests_passed: true,
            detail: "ok".into(), latency_ms: t0.elapsed().as_secs_f64() * 1000.0,
        },
        Ok((false, err)) => SansIoGradeResult {
            compiled: true, pure_sansio: true, tests_passed: false,
            detail: format!("tests failed: {}", truncate_detail(&err)),
            latency_ms: t0.elapsed().as_secs_f64() * 1000.0,
        },
        Err(e) => SansIoGradeResult {
            compiled: true, pure_sansio: true, tests_passed: false,
            detail: e, latency_ms: t0.elapsed().as_secs_f64() * 1000.0,
        },
    }
}

fn run_with_timeout(mut cmd: Command, timeout_ms: u64) -> Result<(bool, String), String> {
    let mut child = cmd.spawn().map_err(|e| format!("spawn failed: {e}"))?;
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    loop {
        match child.try_wait().map_err(|e| format!("wait failed: {e}"))? {
            Some(_) => {
                let out = child.wait_with_output().map_err(|e| format!("collect output failed: {e}"))?;
                if out.status.success() {
                    return Ok((true, String::new()));
                }
                let mut msg = String::from_utf8_lossy(&out.stderr).into_owned();
                if msg.trim().is_empty() {
                    msg = String::from_utf8_lossy(&out.stdout).into_owned();
                }
                return Ok((false, msg));
            }
            None if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("timed out after {timeout_ms} ms"));
            }
            None => std::thread::sleep(Duration::from_millis(5)),
        }
    }
}

fn extract_fenced_block(s: &str) -> Option<&str> {
    let open = s.find("```")?;
    let after_open = &s[open + 3..];
    let body_start = after_open.find('\n')? + 1;
    let body = &after_open[body_start..];
    let close = body.find("```")?;
    Some(body[..close].trim())
}

fn find_fn_start(code: &str, needle: &str) -> Option<usize> {
    let mut offset = 0usize;
    while let Some(pos) = code[offset..].find(needle) {
        let abs = offset + pos;
        let prev_ok = abs == 0 || !is_ident_char(code[..abs].chars().next_back().unwrap_or(' '));
        let next_pos = abs + needle.len();
        let after_ok = needle.ends_with(' ')
            || next_pos >= code.len()
            || !is_ident_char(code[next_pos..].chars().next().unwrap_or(' '));
        if prev_ok && after_ok {
            return Some(abs);
        }
        offset = abs + 1;
    }
    None
}

fn is_ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn scan_balanced_fn_end(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    let (mut i, mut depth, mut seen_open) = (0usize, 0i32, false);
    while i < b.len() {
        if i + 1 < b.len() && b[i] == b'/' && b[i + 1] == b'/' {
            while i < b.len() && b[i] != b'\n' { i += 1; }
            continue;
        }
        if i + 1 < b.len() && b[i] == b'/' && b[i + 1] == b'*' {
            i += 2;
            while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') { i += 1; }
            i = (i + 2).min(b.len());
            continue;
        }
        if b[i] == b'"' {
            i += 1;
            while i < b.len() {
                if b[i] == b'\\' { i += 2; continue; }
                if b[i] == b'"' { i += 1; break; }
                i += 1;
            }
            continue;
        }
        if b[i] == b'\'' {
            if i + 3 < b.len() && b[i + 1] == b'\\' && b[i + 3] == b'\'' { i += 4; continue; }
            if i + 2 < b.len() && b[i + 2] == b'\'' && b[i + 1] != b'\'' { i += 3; continue; }
        }
        if b[i] == b'{' { depth += 1; seen_open = true; }
        else if b[i] == b'}' && seen_open {
            depth -= 1;
            if depth == 0 { return Some(i + 1); }
        }
        i += 1;
    }
    None
}

fn truncate_detail(s: &str) -> String {
    let single: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if single.len() <= 240 { single } else { format!("{}...", &single[..single.floor_char_boundary(240)]) }
}
