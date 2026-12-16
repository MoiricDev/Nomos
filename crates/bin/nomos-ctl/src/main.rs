//! Binary entry point for `nomos-ctl`.

use std::io::IsTerminal;
use std::process::ExitCode;

#[cfg(feature = "cloud-gcs")]
use nomos_app::offload::audit_gcs_prefix_bytes;
#[cfg(feature = "cloud-gcs")]
use nomos_cloud::CloudAuthConfig;
#[cfg(feature = "cloud-gcs")]
use nomos_cloud_gcp::{GcpTokenProvider, GcsObjectStore};
use nomos_ctl::{CliError, Command};

#[cfg(feature = "cloud-gcs")]
fn run_gcs_audit(
    value: &mut serde_json::Value,
    bucket: &str,
    gcs_prefix: Option<&str>,
) -> Result<(), (ExitCode, String)> {
    let prefix = gcs_prefix.unwrap_or("");
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|err| {
            (
                ExitCode::FAILURE,
                format!("failed to build tokio runtime: {err}"),
            )
        })?;
    let auth = GcpTokenProvider::from_config(CloudAuthConfig::default());
    let gcs = GcsObjectStore::new(auth).map_err(|err| (ExitCode::FAILURE, err.to_string()))?;
    let report = rt
        .block_on(audit_gcs_prefix_bytes(&gcs, bucket, prefix, 100))
        .map_err(|err| (ExitCode::FAILURE, err.to_string()))?;
    if let Some(obj) = value.as_object_mut() {
        obj.insert(
            "gcs_audit".to_owned(),
            serde_json::json!({
                "bucket": report.bucket,
                "prefix": report.prefix,
                "pages_fetched": report.pages_fetched,
                "object_count": report.object_count,
                "total_bytes": report.total_bytes,
                "truncated": report.truncated,
            }),
        );
    }
    Ok(())
}

#[cfg(not(feature = "cloud-gcs"))]
fn run_gcs_audit(
    _value: &mut serde_json::Value,
    _bucket: &str,
    _gcs_prefix: Option<&str>,
) -> Result<(), (ExitCode, String)> {
    Err((
        ExitCode::from(2),
        "--gcs-bucket requires nomos-ctl compiled with --features cloud-gcs".to_owned(),
    ))
}

fn main() -> ExitCode {
    let cmd = match nomos_ctl::parse_args(std::env::args().skip(1)) {
        Ok(cmd) => cmd,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::from(2);
        }
    };

    let mut outcome = match nomos_ctl::execute_with_status(&cmd) {
        Ok(outcome) => outcome,
        Err(CliError::Usage(msg)) => {
            eprintln!("usage error: {msg}");
            return ExitCode::from(2);
        }
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::FAILURE;
        }
    };

    if let Command::Audit {
        gcs_bucket: Some(bucket),
        gcs_prefix,
        ..
    } = &cmd
        && let Err((code, msg)) = run_gcs_audit(&mut outcome.value, bucket, gcs_prefix.as_deref())
    {
        eprintln!("{msg}");
        return code;
    }

    let is_tty = std::io::stdout().is_terminal();
    let rendered = nomos_ctl::io::render_output(&outcome.value, outcome.format, is_tty);
    if let Err(err) = nomos_ctl::io::write_output(&rendered, outcome.output.as_deref()) {
        eprintln!("{err}");
        return ExitCode::FAILURE;
    }
    ExitCode::from(outcome.exit_code)
}
