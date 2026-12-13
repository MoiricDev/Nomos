#![forbid(unsafe_code)]

use fabric_telemetry::FabricQueryClient;
use node_ctrl::governor_svc::spawn_adaptive_sampler;
use node_ctrl::lease::LeaseStore;
use node_ctrl::quic_svc::CtrlQuicHandler;
use node_ctrl::server::{CtrlConfig, CtrlState, build_router};
use nomos_protocol::ControlTransportMetrics;
use nomos_protocol_quic::{PinnedIdentity, QuicControlNode, parse_sha256_hex};
use std::net::SocketAddrV6;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::net::TcpListener;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let mut bind_addr = "[::1]:8080".to_owned();
    let mut quic_bind = "[::1]:8443".to_owned();
    let mut db_path: Option<PathBuf> = None;
    let mut fabric_endpoint: Option<String> = None;
    let mut fabric_reader_cred_file: Option<PathBuf> = None;
    let mut allowed_client_pins: Vec<[u8; 32]> = Vec::new();
    let mut cfg = CtrlConfig::default();

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--bind" => {
                if let Some(v) = args.next() {
                    bind_addr = v;
                }
            }
            "--quic-bind" => {
                if let Some(v) = args.next() {
                    quic_bind = v;
                }
            }
            "--quic-allow-pin" => {
                if let Some(v) = args.next() {
                    allowed_client_pins.push(parse_sha256_hex(&v)?);
                }
            }
            "--project" => {
                if let Some(v) = args.next() {
                    cfg.project_id = v;
                }
            }
            "--db" => {
                if let Some(v) = args.next() {
                    db_path = Some(PathBuf::from(v));
                }
            }
            "--wal" => {
                if let Some(v) = args.next() {
                    cfg.wal_path = Some(PathBuf::from(v));
                }
            }
            "--credentials-dir" => {
                if let Some(v) = args.next() {
                    cfg.credentials_dir = Some(PathBuf::from(v));
                }
            }
            "--upstream-llm-url" => {
                if let Some(v) = args.next() {
                    cfg.upstream_llm_url = Some(v);
                }
            }
            "--fabric-endpoint" => {
                if let Some(v) = args.next() {
                    fabric_endpoint = Some(v);
                }
            }
            "--fabric-reader-cred-file" => {
                if let Some(v) = args.next() {
                    fabric_reader_cred_file = Some(PathBuf::from(v));
                }
            }
            _ => {}
        }
    }

    if let Ok(env_pins) = std::env::var("GREEN_INFRA_QUIC_ALLOW_PINS") {
        for raw in env_pins.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            allowed_client_pins.push(parse_sha256_hex(raw)?);
        }
    }

    let leases = match db_path {
        Some(path) => LeaseStore::open(path)?,
        None => LeaseStore::open_in_memory()?,
    };
    let state = Arc::new(CtrlState::new(cfg, leases));

    match (fabric_endpoint, fabric_reader_cred_file) {
        (Some(ep), Some(cred)) => {
            println!(
                "node-ctrl canonical fabric-query polling {ep} (cred_file={})",
                cred.display()
            );
            let qc = FabricQueryClient::detect(ep.clone(), cred);
            state.governor.configure_remote_fabric(ep, qc).await;
        }
        (Some(_), None) | (None, Some(_)) => {
            eprintln!(
                "warning: both --fabric-endpoint and --fabric-reader-cred-file are required for remote custody polling"
            );
        }
        (None, None) => {}
    }

    if quic_bind != "off" {
        let bind_v6: SocketAddrV6 = quic_bind.parse()?;
        let identity = PinnedIdentity::generate(&["node-ctrl", "localhost", "::1"])?;
        if allowed_client_pins.is_empty() {
            // Mandatory mTLS: default to self-pin so anonymous clients are always rejected.
            allowed_client_pins.push(identity.sha256_bytes());
        }
        let node = QuicControlNode::bind_ipv6(bind_v6, identity, allowed_client_pins)?;
        let qaddr = node.local_addr()?;
        let fp = node.local_fingerprint_hex().to_owned();
        let node_arc = Arc::new(node.clone());
        state.governor.attach_quic_node(node_arc).await;
        println!("node-ctrl mTLS QUIC listening on {qaddr} (fp={fp})");
        let handler = Arc::new(CtrlQuicHandler(Arc::clone(&state)));
        let dg_state = Arc::clone(&state);
        tokio::spawn(node.serve(handler, move |dgram| {
            CtrlQuicHandler::on_datagram(&dg_state, dgram);
        }));
    }

    let _sampler = spawn_adaptive_sampler(Arc::clone(&state));
    let app = build_router(state);
    let listener = TcpListener::bind(&bind_addr).await?;
    println!("node-ctrl listening on {}", listener.local_addr()?);
    axum::serve(listener, app).await?;
    Ok(())
}
