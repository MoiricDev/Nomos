#![forbid(unsafe_code)]

use drive_store::catalog::DriveCatalog;
use drive_store::client::{DriveHttpClient, GOOGLE_DRIVE_BASE_URL, PackedDriveStore};
use drive_store::oauth::SecretString;
use node_vcs::server::{VcsServerState, build_router};
use node_vcs::store::VcsStore;
use std::net::SocketAddrV6;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::net::TcpListener;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let mut bind_addr = "[::1]:8081".to_owned();
    let mut data_dir = PathBuf::from("./target/node-vcs-data");
    let mut drive_url = GOOGLE_DRIVE_BASE_URL.to_owned();
    let mut ctrl_webhook: Option<String> = None;
    let mut ctrl_quic: Option<SocketAddrV6> = None;
    let mut ctrl_quic_pin: Option<String> = None;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--bind" => {
                if let Some(v) = args.next() {
                    bind_addr = v;
                }
            }
            "--data-dir" => {
                if let Some(v) = args.next() {
                    data_dir = PathBuf::from(v);
                }
            }
            "--drive-url" => {
                if let Some(v) = args.next() {
                    drive_url = v;
                }
            }
            "--ctrl-ci-webhook" => ctrl_webhook = args.next(),
            "--ctrl-quic" => {
                ctrl_quic = args.next().and_then(|v| v.parse().ok());
            }
            "--ctrl-quic-pin" => ctrl_quic_pin = args.next(),
            _ => {}
        }
    }

    let token = std::env::var_os("CREDENTIALS_DIRECTORY")
        .and_then(|dir| std::fs::read_to_string(PathBuf::from(dir).join("drive-access-token")).ok())
        .map(|s| s.trim().to_owned())
        .unwrap_or_default();

    let catalog = DriveCatalog::open(data_dir.join("catalog.sqlite"))?;
    let http = DriveHttpClient::new(drive_url, SecretString::new(token))?;
    let packed = PackedDriveStore::new(catalog, http, 4 * 1024 * 1024, 1);
    let store = VcsStore::open(Some(&data_dir.join("refs.sqlite")), packed)?;
    let state = Arc::new(
        VcsServerState::new(store, ctrl_webhook).with_ctrl_quic_pinned(ctrl_quic, ctrl_quic_pin),
    );
    let listener = TcpListener::bind(&bind_addr).await?;
    println!(
        "node-vcs listening on {} (quic-client-fp={})",
        listener.local_addr()?,
        state.local_quic_fingerprint_hex()
    );
    axum::serve(listener, build_router(state)).await?;
    Ok(())
}
