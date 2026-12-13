use std::fs::OpenOptions;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use leonardo_flywheel::sys_metrics::sha256_file;
use serde::Deserialize;

use super::admission::{Bundle, Job};
use super::ledger::{Arm, Checkpoint, Reservation};

const WORKSPACE: &str = "/home/kmosoti/Development/colab-rust-ml";
const POLL_INTERVAL: Duration = Duration::from_secs(15);
const QUERIES: u64 = 15;
const SHUTDOWN_SECONDS: u64 = 50;
const EMPTY_SESSIONS: &str = "[colab-rs] No active sessions found on server.";
pub const CHECKPOINT_FILES: [&str; 3] = ["manifest.json", "adapters.safetensors", "optimizer.mpk"];

pub struct Colab<'a> {
    config: PathBuf,
    executable: &'a str,
    prefix: &'a [&'a str],
    cwd: &'a Path,
}

#[derive(Debug, Eq, PartialEq)]
pub struct Usage {
    pub balance: u64,
    pub rate: u64,
    pub active: u64,
}

impl Colab<'_> {
    pub fn new(archive: &Path) -> Self {
        Self {
            config: archive.join("colab-sessions.json"),
            executable: "cargo",
            prefix: &["+1.100.0", "run", "--offline", "-p", "xtask", "--", "colab"],
            cwd: Path::new(WORKSPACE),
        }
    }

    fn timed(&self, seconds: u64, grace: u64) -> Command {
        let mut command = Command::new("/usr/bin/timeout");
        command
            .arg("--signal=INT")
            .arg(format!("--kill-after={grace}s"))
            .arg(format!("{seconds}s"))
            .arg(self.executable)
            .args(self.prefix)
            .arg("--config")
            .arg(&self.config)
            .current_dir(self.cwd)
            .process_group(0)
            .stdin(Stdio::null());
        command
    }

    fn query(&self, action: &str, args: &[&str]) -> Result<String> {
        let output = self.timed(QUERIES, 2).arg(action).args(args).output()?;
        ensure!(
            output.status.success(),
            "bounded Colab {action} request failed: {}",
            output.status
        );
        String::from_utf8(output.stdout).context("invalid Colab output")
    }

    pub fn usage(&self) -> Result<Usage> {
        let raw = self.query("usage", &[])?;
        parse_usage(&raw)
    }

    pub fn idle(&self) -> Result<Usage> {
        ensure!(
            self.query("sessions", &[])?.trim() == EMPTY_SESSIONS,
            "the Colab account has an active or untracked session"
        );
        let usage = self.usage()?;
        ensure!(
            usage.active == 0 && usage.rate == 0,
            "the Colab account is still consuming CU"
        );
        Ok(usage)
    }

    pub fn stop_owned(&self, session: &str) -> Result<()> {
        let current = self.query("sessions", &[])?;
        if current
            .lines()
            .any(|line| line.starts_with(&format!("[{session}] ")))
        {
            self.query("stop", &["--session", session])?;
        }
        Ok(())
    }

    pub fn settled_balance(&self) -> Result<u64> {
        let first = self.idle()?;
        thread::sleep(Duration::from_secs(3));
        let second = self.idle()?;
        ensure!(first == second, "Colab billing is still changing");
        Ok(second.balance)
    }

    pub fn launch(
        &self,
        job: &Job,
        bundle: &Bundle,
        session: &str,
        dest: &Path,
        before: &Usage,
        ceiling: u64,
    ) -> Result<()> {
        let log = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(dest.join("xtask.log"))?;
        let mut command = self.timed(job.wall_seconds - SHUTDOWN_SECONDS, 15);
        let run_dir = format!("/tmp/x50/{session}/runs");
        let step = "latest";
        command
            .arg("exec-bin")
            .arg(&job.binary.path)
            .arg("--require-hf-token")
            .args(job.gpu.xtask_args())
            .args([
                "--session",
                session,
                "--max-minutes",
                &job.max_minutes.to_string(),
            ])
            .args([
                "--max-ccu",
                &format_cu(ceiling),
                "--min-reserve-ccu",
                "50.00",
            ])
            .arg("--log-dir")
            .arg(dest.join("pipeline"));
        for name in CHECKPOINT_FILES {
            command.arg("--download").arg(format!(
                "{run_dir}/{step}/{name}:{}",
                dest.join(name).display()
            ));
        }
        command
            .args(["--", "--accelerator", job.gpu.accelerator()])
            .args(["--x50-arm", arm_name(job.arm)])
            .args(["--x50-bundle", &bundle.repo])
            .args(["--x50-bundle-revision", &bundle.revision])
            .args(["--x50-bundle-index", &bundle.index])
            .args(["--x50-bundle-sha256", &bundle.index_sha256])
            .args(["--x50-bundle-dir", &format!("/tmp/x50/{session}/inputs")])
            .args(["--x50-manifest-sha256", &bundle.manifest_sha256])
            .args(["--x50-run-dir", &run_dir])
            .args(["--x50-step-limit", &job.step_limit.to_string()]);
        if let Some(resume) = &job.resume_checkpoint_sha256 {
            command.args(["--x50-resume-sha256", resume]);
        }
        let child = command
            .env("COLAB_CLI_ASSIGN_RETRIES", job.gpu.retries())
            .stdout(Stdio::from(log.try_clone()?))
            .stderr(Stdio::from(log))
            .spawn()
            .context("starting bounded Colab launcher")?;
        self.monitor(child, before, job.gpu.rate(), ceiling)
    }

    fn monitor(&self, mut child: Child, before: &Usage, rate: u64, ceiling: u64) -> Result<()> {
        let mut next_sample = Instant::now() + POLL_INTERVAL;
        loop {
            if let Some(status) = child.try_wait()? {
                ensure!(
                    status.success(),
                    "Colab workload or teardown failed: {status}"
                );
                return Ok(());
            }
            if Instant::now() >= next_sample {
                let sampled = self.usage().and_then(|usage| {
                    ensure!(
                        usage.active <= 1 && usage.rate <= rate,
                        "live Colab assignment or rate exceeded reservation"
                    );
                    let spent = before
                        .balance
                        .checked_sub(usage.balance)
                        .context("live Colab balance increased")?;
                    ensure!(
                        spent < ceiling,
                        "live Colab charge reached reservation ceiling"
                    );
                    Ok(())
                });
                if let Err(error) = sampled {
                    // The launcher is its own process group. SIGINT asks xtask's guard
                    // to release this session before the independent timeout escalates.
                    let group = format!("-{}", child.id());
                    let _ = Command::new("/usr/bin/kill")
                        .args(["-INT", "--", &group])
                        .status();
                    let until = Instant::now() + Duration::from_secs(15);
                    while Instant::now() < until && child.try_wait()?.is_none() {
                        thread::sleep(Duration::from_millis(200));
                    }
                    if child.try_wait()?.is_none() {
                        let _ = Command::new("/usr/bin/kill")
                            .args(["-KILL", "--", &group])
                            .status();
                        child.wait()?;
                    }
                    return Err(error);
                }
                next_sample = Instant::now() + POLL_INTERVAL;
            }
            thread::sleep(Duration::from_millis(200));
        }
    }
}

#[derive(Deserialize)]
struct CheckpointManifest {
    schema: String,
    arm: Arm,
    run_manifest_sha256: String,
    adapters_sha256: String,
    optimizer_sha256: String,
    global_step: u64,
}

pub fn checkpoint(reserved: &Reservation, dir: &Path) -> Result<Checkpoint> {
    let manifest = dir.join(CHECKPOINT_FILES[0]);
    let metadata = manifest.metadata()?;
    ensure!(
        metadata.is_file() && metadata.len() <= (1 << 20),
        "invalid checkpoint manifest"
    );
    let data = std::fs::read(&manifest)?;
    let record: CheckpointManifest = serde_json::from_slice(&data)?;
    ensure!(
        record.schema == "barb.x50.adapter-checkpoint.v1"
            && record.arm == reserved.arm
            && record.run_manifest_sha256 == reserved.run_manifest_sha256
            && (reserved.step_floor + 1..=reserved.step_limit).contains(&record.global_step)
            && record.adapters_sha256 == sha256_file(&dir.join(CHECKPOINT_FILES[1]))?
            && record.optimizer_sha256 == sha256_file(&dir.join(CHECKPOINT_FILES[2]))?,
        "downloaded checkpoint files do not match the frozen step and manifest"
    );
    Ok(Checkpoint {
        sha256: leonardo_flywheel::sys_metrics::sha256_bytes(&data),
        step: record.global_step,
    })
}

pub fn arm_name(arm: Arm) -> &'static str {
    match arm {
        Arm::T1 => "t1",
        Arm::T2 => "t2",
    }
}

fn format_cu(centicu: u64) -> String {
    format!("{}.{:02}", centicu / 100, centicu % 100)
}

fn parse_usage(raw: &str) -> Result<Usage> {
    let balance = exactly_one(raw, "Current balance: ")?
        .strip_suffix(" compute units")
        .context("wrong CU balance unit")?;
    let rate = exactly_one(raw, "Usage rate: ")?
        .strip_suffix("/hr")
        .context("wrong CU rate unit")?;
    let active = exactly_one(raw, "Active assignments: ")?.parse()?;
    Ok(Usage {
        balance: centicu(balance)?,
        rate: centicu(rate)?,
        active,
    })
}

fn exactly_one<'a>(raw: &'a str, prefix: &str) -> Result<&'a str> {
    let mut values = raw.lines().filter_map(|line| line.strip_prefix(prefix));
    let value = values
        .next()
        .with_context(|| format!("missing Colab telemetry field {prefix}"))?;
    ensure!(
        values.next().is_none(),
        "duplicate Colab telemetry field {prefix}"
    );
    Ok(value)
}

fn centicu(raw: &str) -> Result<u64> {
    let Some((whole, fractional)) = raw.split_once('.') else {
        bail!("CU telemetry lacks fixed decimal precision");
    };
    ensure!(
        fractional.len() == 2
            && !whole.is_empty()
            && whole
                .bytes()
                .chain(fractional.bytes())
                .all(|b| b.is_ascii_digit()),
        "invalid fixed-precision CU telemetry"
    );
    u64::checked_mul(whole.parse()?, 100)
        .and_then(|cu| cu.checked_add(fractional.parse::<u64>().unwrap()))
        .context("CU telemetry overflow")
}

#[cfg(test)]
#[path = "colab_tests.rs"]
mod tests;
