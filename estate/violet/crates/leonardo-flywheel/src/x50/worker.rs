use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};

use super::c0b::C0b;
use super::cohort::{Episode, request_for_prompt, turn_request};
use super::process::JsonProcess;
use super::runner::validate_reply;
use super::types::{Arm, MAX_WALL_MS, Manifest};

pub struct WorkerPool {
    backend: Option<Backend>,
    generation: u64,
    frozen_donor: bool,
}
enum Backend {
    Barb(JsonProcess),
    Qwen(C0b),
}

impl Backend {
    fn start(arm: Arm, m: &Manifest, out: &Path, generation: u64) -> Result<Self> {
        if arm == Arm::C0b {
            let log = out.with_extension(format!("qwen-server-{generation}.log"));
            ensure!(!log.exists(), "C0b server log already exists");
            return Ok(Self::Qwen(C0b::start(m, &log)?));
        }
        let engine = &m.engines[&arm.engine_arm()];
        let verifier = m.verifier.path.to_str().context("non-UTF8 verifier path")?;
        let mut args = engine.arguments.clone();
        args.extend([
            "--session-stdio".into(),
            "--metron-verifier".into(),
            verifier.into(),
        ]);
        if arm == Arm::C0a {
            args.push("--legacy-chat".into());
        }
        Ok(Self::Barb(JsonProcess::start(
            &engine.binary.path,
            &args,
            false,
        )?))
    }

    fn reset(&mut self) -> Result<()> {
        match self {
            Self::Barb(p) => {
                let response = p.exchange(&json!({"type":"reset"}), admin_deadline())?;
                ensure!(response["type"] == "reset", "BARB reset failed: {response}");
            }
            Self::Qwen(p) => p.reset(),
        }
        Ok(())
    }

    fn prepare(&mut self, arm: Arm, ep: &Episode, m: &Manifest, wall_ms: u64) -> Result<()> {
        // Donor trajectories are frozen before the scored turn starts. All visible history
        // during scoring still comes from the common candidate envelope.
        if arm.wrong_episode() {
            let donor = ep
                .wrong_episode
                .as_ref()
                .context("missing frozen wrong-episode donor")?;
            self.reset()?;
            for (index, prompt) in donor.turns.iter().enumerate() {
                let request = request_for_prompt(Arm::K32, ep, prompt, index, m, wall_ms);
                let response =
                    self.turn(&request, Instant::now() + Duration::from_millis(wall_ms))?;
                validate_reply(&response, index, m)?;
            }
            let Self::Barb(p) = self else {
                anyhow::bail!("state substitution requires BARB");
            };
            let response =
                p.exchange(&json!({"type":"freeze","label":"wrong"}), admin_deadline())?;
            ensure!(
                response["type"] == "freeze",
                "BARB freeze failed: {response}"
            );
        }
        self.reset()
    }

    fn release_donor(&mut self) -> Result<()> {
        let Self::Barb(process) = self else {
            anyhow::bail!("frozen donor requires BARB");
        };
        let response = process.exchange(
            &json!({"type":"drop_frozen","label":"wrong"}),
            admin_deadline(),
        )?;
        ensure!(
            response["type"] == "drop_frozen" && response["label"] == "wrong",
            "BARB did not release the frozen donor: {response}"
        );
        Ok(())
    }

    fn turn(&mut self, request: &Value, deadline: Instant) -> Result<Value> {
        match self {
            Self::Barb(p) => p.exchange(request, deadline),
            Self::Qwen(p) => p.turn(request, deadline),
        }
    }
}

pub fn admin_deadline() -> Instant {
    Instant::now() + Duration::from_millis(MAX_WALL_MS)
}

impl WorkerPool {
    pub fn new() -> Self {
        Self {
            backend: None,
            generation: 0,
            frozen_donor: false,
        }
    }

    pub fn prepare(
        &mut self,
        arm: Arm,
        ep: &Episode,
        m: &Manifest,
        out: &Path,
        warm: &Episode,
        wall_ms: u64,
    ) -> Result<()> {
        if self.backend.is_none() {
            self.generation += 1;
            let mut backend = Backend::start(arm, m, out, self.generation)?;
            backend.reset()?;
            let warmup = turn_request(arm.engine_arm(), warm, 0, m, MAX_WALL_MS);
            let reply = backend.turn(&warmup, admin_deadline())?;
            validate_reply(&reply, 0, m).context("warm-up")?;
            self.backend = Some(backend);
        }
        let backend = self.backend.as_mut().context("worker is unavailable")?;
        let release = if self.frozen_donor {
            backend.release_donor()
        } else {
            Ok(())
        };
        let result = release.and_then(|()| backend.prepare(arm, ep, m, wall_ms));
        self.frozen_donor = result.is_ok() && arm.wrong_episode();
        if result.is_err() {
            self.backend.take();
        }
        result
    }

    pub fn turn(&mut self, request: &Value, deadline: Instant) -> Result<Value> {
        let result = self
            .backend
            .as_mut()
            .context("worker is unavailable")?
            .turn(request, deadline);
        if result.is_err() {
            self.backend.take();
            self.frozen_donor = false;
        }
        result
    }
}
