//! Binary entry point for `nomos-offload-worker`.

#![forbid(unsafe_code)]

use std::process::ExitCode;

use nomos_cloud::CloudAuthConfig;
use nomos_cloud_gcp::{GcpTokenProvider, GcsObjectStore};
use nomos_core::offload::staging::WorkerEnvSpec;
use tokio::signal::unix::{SignalKind, signal};

#[tokio::main]
async fn main() -> ExitCode {
    let env_spec = WorkerEnvSpec::canonical();
    if let Err(err) = env_spec.validate() {
        eprintln!("worker env validation failed: {err}");
        return ExitCode::FAILURE;
    }
    if let Err(err) = GcsObjectStore::new(GcpTokenProvider::from_config(CloudAuthConfig::default()))
    {
        eprintln!("failed to initialize GCS object store: {err}");
        return ExitCode::FAILURE;
    }

    let mut sigterm = match signal(SignalKind::terminate()) {
        Ok(sig) => sig,
        Err(err) => {
            eprintln!("failed to install SIGTERM handler: {err}");
            return ExitCode::FAILURE;
        }
    };

    tokio::select! {
        _ = sigterm.recv() => {
            // Preemption flush window is bounded to <= 25s by WorkerEnvSpec.
            if let Err(err) = nomos_offload_worker::run_preemption_flush(&env_spec, async { Ok(()) }).await {
                eprintln!("preemption flush failed: {err}");
                return ExitCode::FAILURE;
            }
            ExitCode::SUCCESS
        }
        _ = tokio::signal::ctrl_c() => ExitCode::SUCCESS,
    }
}
