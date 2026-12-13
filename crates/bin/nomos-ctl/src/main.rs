//! Binary entry point for `nomos-ctl`.

use std::process::ExitCode;

use nomos_app::offload::audit_gcs_prefix_bytes;
use nomos_cloud::CloudAuthConfig;
use nomos_cloud_gcp::{GcpTokenProvider, GcsObjectStore};
use nomos_ctl::Command;

fn main() -> ExitCode {
    let cmd = match nomos_ctl::parse_args(std::env::args().skip(1)) {
        Ok(cmd) => cmd,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::from(2);
        }
    };

    let mut value = match nomos_ctl::execute(&cmd) {
        Ok(value) => value,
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
    {
        let prefix = gcs_prefix.as_deref().unwrap_or("");
        let rt = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(rt) => rt,
            Err(err) => {
                eprintln!("failed to build tokio runtime: {err}");
                return ExitCode::FAILURE;
            }
        };
        let auth = GcpTokenProvider::from_config(CloudAuthConfig::default());
        let gcs = match GcsObjectStore::new(auth) {
            Ok(store) => store,
            Err(err) => {
                eprintln!("{err}");
                return ExitCode::FAILURE;
            }
        };
        match rt.block_on(audit_gcs_prefix_bytes(&gcs, bucket, prefix, 100)) {
            Ok(report) => {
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
            }
            Err(err) => {
                eprintln!("{err}");
                return ExitCode::FAILURE;
            }
        }
    }

    println!("{value}");
    ExitCode::SUCCESS
}
