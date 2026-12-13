use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;

const IPC_CAP: usize = 1 << 20;

pub struct JsonProcess {
    child: Child,
    request: Option<SyncSender<Vec<u8>>>,
    response: Receiver<Result<Value>>,
}

impl JsonProcess {
    pub fn start(binary: &Path, args: &[String], one_shot: bool) -> Result<Self> {
        let mut child = Command::new(binary)
            .args(args)
            .env("HF_HUB_OFFLINE", "1")
            .env("TRANSFORMERS_OFFLINE", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .with_context(|| format!("spawning {}", binary.display()))?;
        let mut input = Some(child.stdin.take().context("missing child stdin")?);
        let mut output = BufReader::new(child.stdout.take().context("missing child stdout")?);
        let (req_tx, req_rx) = sync_channel::<Vec<u8>>(1);
        let (res_tx, res_rx) = sync_channel::<Result<Value>>(1);
        thread::spawn(move || {
            for bytes in req_rx {
                let mut exchange = || -> Result<Value> {
                    let writer = input.as_mut().context("child stdin closed")?;
                    writer.write_all(&bytes)?;
                    writer.flush()?;
                    let mut line = Vec::new();
                    if one_shot {
                        // The verifier reads a bounded complete document before checking it.
                        input.take();
                        output
                            .by_ref()
                            .take(IPC_CAP as u64 + 1)
                            .read_to_end(&mut line)?;
                    } else {
                        output
                            .by_ref()
                            .take(IPC_CAP as u64 + 1)
                            .read_until(b'\n', &mut line)?;
                    }
                    ensure!(
                        !line.is_empty() && line.len() <= IPC_CAP,
                        "invalid IPC response length"
                    );
                    Ok(serde_json::from_slice(&line)?)
                };
                let result = exchange();
                let failed = result.is_err();
                if res_tx.send(result).is_err() || one_shot || failed {
                    break;
                }
            }
        });
        Ok(Self {
            child,
            request: Some(req_tx),
            response: res_rx,
        })
    }

    pub fn exchange(&mut self, request: &Value, deadline: Instant) -> Result<Value> {
        let mut bytes = serde_json::to_vec(request)?;
        bytes.push(b'\n');
        ensure!(bytes.len() <= IPC_CAP, "IPC request exceeds envelope");
        self.request
            .as_ref()
            .context("process input closed")?
            .try_send(bytes)?;
        let result = self
            .response
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .context("IPC deadline or process exit")
            .and_then(|reply| reply);
        if result.is_err() {
            self.stop();
        }
        result
    }

    fn stop(&mut self) {
        self.request.take();
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
        }
        let _ = self.child.wait();
    }

    pub fn wait_success(&mut self, deadline: Instant) -> Result<()> {
        self.request.take();
        loop {
            if let Some(status) = self.child.try_wait()? {
                ensure!(status.success(), "verifier exited with {status}");
                return Ok(());
            }
            if Instant::now() >= deadline {
                bail!("verifier deadline");
            }
            thread::sleep(Duration::from_millis(1));
        }
    }
}

impl Drop for JsonProcess {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn exchanges_multiple_json_lines_and_closes_one_shot_input() {
        for one_shot in [false, true] {
            let mut process = JsonProcess::start(Path::new("/usr/bin/cat"), &[], one_shot).unwrap();
            let count = if one_shot { 1 } else { 3 };
            for i in 1..=count {
                let payload = json!({"revision": i, "s": "á"});
                let deadline = Instant::now() + Duration::from_secs(2);
                assert_eq!(process.exchange(&payload, deadline).unwrap(), payload);
            }
            if one_shot {
                process
                    .wait_success(Instant::now() + Duration::from_secs(2))
                    .unwrap();
            }
        }
    }

    #[test]
    fn deadline_invalidates_transport_before_any_later_exchange() {
        let mut process =
            JsonProcess::start(Path::new("/usr/bin/sleep"), &["2".into()], false).unwrap();
        assert!(
            process
                .exchange(&json!({}), Instant::now() + Duration::from_millis(10))
                .is_err()
        );
        assert!(process.request.is_none());
    }
}
