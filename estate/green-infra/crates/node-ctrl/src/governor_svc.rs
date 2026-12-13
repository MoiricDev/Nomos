use crate::governor_telemetry::{build_telemetry_response, sample_from_bundle};
use crate::secrets_posture::{DEFAULT_SEALED_CREDS_DIR, probe_local_posture};
use crate::server::CtrlState;
use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::sse::{Event, KeepAlive, Sse};
use fabric_telemetry::{FabricBundle, FabricClient, FabricQueryClient};
use green_reconciler::governor::{
    GovernorConfig, GovernorDirective, GovernorForecast, PressureTier, ResourceSample,
    ServiceGovernor,
};
use nomos_protocol::{ControlTransportMetrics, QuicStats, TelemetryDatagram};
use nomos_protocol_quic::QuicControlNode;
use std::convert::Infallible;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{Mutex, broadcast};
use tokio_stream::StreamExt;
use tokio_stream::wrappers::BroadcastStream;

pub use crate::governor_dto::{
    GovernorDirectiveDto, GovernorForecastDto, GovernorReasonDto, GovernorResponse,
    PressureTierDto, RemoteCustodySnapshot, SampleIngestReq, TelemetryResponse, UiForwardRouteSpec,
    UiRoutesResponse,
};
pub use crate::governor_telemetry::parse_canonical_progress;

const DEFAULT_FABRIC_ENDPOINT: &str = "[fd10:100::4]:17440";

struct GovernorState {
    engine: ServiceGovernor,
    last_forecast: GovernorForecast,
    last_directive: GovernorDirective,
    last_ts_ns: u64,
}

impl Default for GovernorState {
    fn default() -> Self {
        let mut engine = ServiceGovernor::new(GovernorConfig::default());
        let init = ResourceSample {
            timestamp_ns: 0,
            memory_used_bytes: 64 * 1024 * 1024,
            memory_total_bytes: 256 * 1024 * 1024,
            ..ResourceSample::default()
        };
        let (last_forecast, last_directive) = engine.observe(&init);
        Self {
            engine,
            last_forecast,
            last_directive,
            last_ts_ns: 0,
        }
    }
}

pub struct GovernorHub {
    gov: Mutex<GovernorState>,
    latest_fabric: Mutex<Option<FabricBundle>>,
    remote_client: Mutex<Option<(String, FabricQueryClient)>>,
    latest_remote: Mutex<Option<RemoteCustodySnapshot>>,
    quic_node: Mutex<Option<Arc<QuicControlNode>>>,
    creds_dir: Option<PathBuf>,
    events_tx: broadcast::Sender<String>,
}

impl Default for GovernorHub {
    fn default() -> Self {
        Self::with_credentials_dir(None)
    }
}

impl GovernorHub {
    pub fn with_credentials_dir(creds_dir: Option<PathBuf>) -> Self {
        let (events_tx, _) = broadcast::channel(32);
        Self {
            gov: Mutex::new(GovernorState::default()),
            latest_fabric: Mutex::new(None),
            remote_client: Mutex::new(None),
            latest_remote: Mutex::new(None),
            quic_node: Mutex::new(None),
            creds_dir,
            events_tx,
        }
    }

    pub async fn configure_remote_fabric(&self, endpoint: String, client: FabricQueryClient) {
        *self.remote_client.lock().await = Some((endpoint.clone(), client));
        *self.latest_remote.lock().await = Some(RemoteCustodySnapshot {
            endpoint,
            ..Default::default()
        });
    }

    pub async fn attach_quic_node(&self, node: Arc<QuicControlNode>) {
        *self.quic_node.lock().await = Some(node);
    }

    pub async fn current_quic_stats(&self) -> QuicStats {
        match self.quic_node.lock().await.as_ref() {
            Some(node) => node.stats(),
            None => QuicStats::default(),
        }
    }

    pub async fn ingest_sample(
        &self,
        sample: ResourceSample,
    ) -> (GovernorForecast, GovernorDirective) {
        let out = {
            let mut st = self.gov.lock().await;
            let (fc, dir) = st.engine.observe(&sample);
            st.last_forecast = fc;
            st.last_directive = dir;
            st.last_ts_ns = sample.timestamp_ns;
            (fc, dir)
        };
        self.emit_event().await;
        out
    }

    pub async fn ingest_datagram(
        &self,
        dgram: TelemetryDatagram,
    ) -> (GovernorForecast, GovernorDirective) {
        let sample = {
            let st = self.gov.lock().await;
            ResourceSample {
                timestamp_ns: st.last_ts_ns.saturating_add(1_000_000_000),
                cpu_some_avg10_bps: dgram.cpu_pressure_bps,
                mem_some_avg10_bps: dgram.memory_pressure_bps,
                io_some_avg10_bps: dgram.io_pressure_bps,
                memory_used_bytes: u64::from(dgram.memory_pressure_bps) * 26_214,
                memory_total_bytes: 256 * 1024 * 1024,
                ..ResourceSample::default()
            }
        };
        self.ingest_sample(sample).await
    }

    pub async fn agent_admission_blocked(&self) -> Option<String> {
        let dir = self.gov.lock().await.last_directive;
        if dir.tier == PressureTier::Critical || !dir.admit_batch {
            Some(format!(
                "AgentSandbox lease paused by unified nomos-core governor ({:?})",
                dir.reason
            ))
        } else {
            None
        }
    }

    pub async fn control_poll_ms(&self) -> u64 {
        match self.gov.lock().await.last_directive.tier {
            PressureTier::Normal => 5_000,
            PressureTier::Elevated => 10_000,
            PressureTier::High => 20_000,
            PressureTier::Critical => 30_000,
        }
    }

    pub async fn snapshot_governor(&self) -> GovernorResponse {
        let (fc, dir) = {
            let st = self.gov.lock().await;
            (st.last_forecast, st.last_directive)
        };
        GovernorResponse {
            forecast: fc.into(),
            directive: dir.into(),
            quic: self.current_quic_stats().await,
        }
    }

    pub async fn snapshot_telemetry(&self) -> TelemetryResponse {
        let quic = self.current_quic_stats().await;
        let bundle = self.latest_fabric.lock().await.clone();
        let remote = self.latest_remote.lock().await.clone();
        let secrets = probe_local_posture(
            self.creds_dir.as_deref(),
            std::path::Path::new(DEFAULT_SEALED_CREDS_DIR),
        );
        build_telemetry_response(bundle.as_ref(), remote.as_ref(), quic, secrets)
    }

    pub async fn snapshot_ui_routes(&self) -> UiRoutesResponse {
        let tier: PressureTierDto = self.gov.lock().await.last_directive.tier.into();
        let fabric_ep = self
            .remote_client
            .lock()
            .await
            .as_ref()
            .map_or_else(|| DEFAULT_FABRIC_ENDPOINT.to_owned(), |(ep, _)| ep.clone());
        let routes = vec![
            UiForwardRouteSpec {
                service: "control-plane".into(),
                tab_title: "Ctrl · WASM".into(),
                mode: "web".into(),
                api_uri: "http://[::1]:8080/v1/governor".into(),
                web_url: Some("http://[::1]:8080/".into()),
                priority: "critical".into(),
                cache_ttl_ms: 2_500,
            },
            UiForwardRouteSpec {
                service: "fabrico11y".into(),
                tab_title: "Fabric Studio".into(),
                mode: "api".into(),
                api_uri: format!("fabric://{fabric_ep}/custody"),
                web_url: None,
                priority: "critical".into(),
                cache_ttl_ms: 4_000,
            },
            UiForwardRouteSpec {
                service: "vcs-storage".into(),
                tab_title: "VCS Explorer".into(),
                mode: "api".into(),
                api_uri: "http://[::1]:8081/v1/stats".into(),
                web_url: None,
                priority: "standard".into(),
                cache_ttl_ms: 5_000,
            },
            UiForwardRouteSpec {
                service: "wireguard".into(),
                tab_title: "WG0 Mesh".into(),
                mode: "api".into(),
                api_uri: "wg://fd10:100::/64:51820".into(),
                web_url: None,
                priority: "standard".into(),
                cache_ttl_ms: 6_000,
            },
            UiForwardRouteSpec {
                service: "spot-ci".into(),
                tab_title: "Spot CI Queue".into(),
                mode: "api".into(),
                api_uri: "http://[::1]:8080/health".into(),
                web_url: None,
                priority: "background".into(),
                cache_ttl_ms: 5_000,
            },
            UiForwardRouteSpec {
                service: "storage-mem".into(),
                tab_title: "Host Storage".into(),
                mode: "api".into(),
                api_uri: "procfs://localhost/meminfo".into(),
                web_url: None,
                priority: "standard".into(),
                cache_ttl_ms: 3_000,
            },
            UiForwardRouteSpec {
                service: "agent".into(),
                tab_title: "Agent Sandbox".into(),
                mode: "api".into(),
                api_uri: "metron://fd10:100::3/sandbox".into(),
                web_url: None,
                priority: "background".into(),
                cache_ttl_ms: 8_000,
            },
        ];
        UiRoutesResponse { tier, routes }
    }

    pub async fn refresh_remote_custody(&self) {
        let Some((endpoint, client)) = self.remote_client.lock().await.clone() else {
            return;
        };
        {
            let mut guard = self.latest_remote.lock().await;
            if let Some(prev) = guard.as_mut()
                && prev.backoff_skips > 0
            {
                prev.backoff_skips -= 1;
                return;
            }
        }
        let prev_fails = self
            .latest_remote
            .lock()
            .await
            .as_ref()
            .map_or(0, |r| r.consecutive_failures);
        let snap = match client.progress().await {
            Ok(val) => {
                let (authority, frontiers) = parse_canonical_progress(&val);
                RemoteCustodySnapshot {
                    endpoint,
                    online: true,
                    authority,
                    frontiers,
                    error: None,
                    consecutive_failures: 0,
                    backoff_skips: 0,
                }
            }
            Err(err) => {
                let fails = prev_fails.saturating_add(1);
                let skips = (1u8 << fails.min(3).saturating_sub(1)).min(4);
                RemoteCustodySnapshot {
                    endpoint,
                    online: false,
                    error: Some(err),
                    consecutive_failures: fails,
                    backoff_skips: skips,
                    ..Default::default()
                }
            }
        };
        *self.latest_remote.lock().await = Some(snap);
    }

    pub async fn refresh_from_fabric(&self, fc: &FabricClient) {
        let (bundle, ()) = tokio::join!(fc.collect_fast(), self.refresh_remote_custody());
        let sample = sample_from_bundle(&bundle);
        {
            let mut st = self.gov.lock().await;
            let (fc, dir) = st.engine.observe(&sample);
            st.last_forecast = fc;
            st.last_directive = dir;
            st.last_ts_ns = sample.timestamp_ns;
        }
        *self.latest_fabric.lock().await = Some(bundle);
        self.emit_event().await;
    }

    pub async fn emit_event(&self) {
        if self.events_tx.receiver_count() == 0 {
            return;
        }
        let (gov, tele) = (
            self.snapshot_governor().await,
            self.snapshot_telemetry().await,
        );
        if let Ok(line) =
            serde_json::to_string(&serde_json::json!({ "governor": gov, "telemetry": tele }))
        {
            let _ = self.events_tx.send(line);
        }
    }
}

pub fn spawn_adaptive_sampler(state: Arc<CtrlState>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let fc = FabricClient::detect(None);
        loop {
            state.governor.refresh_from_fabric(&fc).await;
            let wait_ms = state.governor.control_poll_ms().await;
            tokio::time::sleep(Duration::from_millis(wait_ms)).await;
        }
    })
}

pub(crate) async fn get_governor(State(st): State<Arc<CtrlState>>) -> Json<GovernorResponse> {
    Json(st.governor.snapshot_governor().await)
}

pub(crate) async fn post_governor_sample(
    State(st): State<Arc<CtrlState>>,
    Json(req): Json<SampleIngestReq>,
) -> (
    StatusCode,
    Json<(GovernorForecastDto, GovernorDirectiveDto)>,
) {
    let (fc, dir) = st.governor.ingest_sample(req.into()).await;
    (StatusCode::OK, Json((fc.into(), dir.into())))
}

pub(crate) async fn get_telemetry(State(st): State<Arc<CtrlState>>) -> Json<TelemetryResponse> {
    Json(st.governor.snapshot_telemetry().await)
}

pub(crate) async fn get_ui_routes(State(st): State<Arc<CtrlState>>) -> Json<UiRoutesResponse> {
    Json(st.governor.snapshot_ui_routes().await)
}

pub(crate) async fn get_events_sse(
    State(st): State<Arc<CtrlState>>,
) -> Sse<impl tokio_stream::Stream<Item = Result<Event, Infallible>>> {
    let stream = BroadcastStream::new(st.governor.events_tx.subscribe())
        .filter_map(|msg| msg.ok().map(|data| Ok(Event::default().data(data))));
    Sse::new(stream).keep_alive(KeepAlive::new().interval(Duration::from_secs(15)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn parse_canonical_progress_handles_decimal_strings_and_u64() {
        let v = serde_json::json!({"result": "progress", "authority": "auth-moiric-1", "frontiers": {"spindle-node-ctrl": "142", "spindle-node-vcs": 88}});
        let (auth, map) = parse_canonical_progress(&v);
        assert_eq!(auth.as_deref(), Some("auth-moiric-1"));
        assert_eq!(map.get("spindle-node-ctrl"), Some(&142));
        assert_eq!(map.get("spindle-node-vcs"), Some(&88));
    }

    #[tokio::test(flavor = "current_thread")]
    async fn remote_fabric_query_populates_telemetry_and_sse_events() {
        let dir = std::env::temp_dir().join(format!("node-ctrl-fq-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let cred = dir.join("reader.token");
        std::fs::write(&cred, "super-secret-reader-token-99\n").unwrap();
        let stub = dir.join("fabric-query-stub");
        std::fs::write(&stub, "#!/bin/sh\n[ -z \"${FABRIC_CREDENTIAL:-}\" ] || exit 2\nTOK=\"$(tr -d '\\r\\n' < \"$FABRIC_CREDENTIAL_FILE\")\"\nif [ \"$FABRIC_ENDPOINT\" = \"[fd10:100::4]:17440\" ] && [ \"$TOK\" = \"super-secret-reader-token-99\" ]; then echo '{\"result\":\"progress\",\"authority\":\"moiric-canon\",\"frontiers\":{\"spindle-node-observability\":\"51\",\"spindle-node-ctrl\":\"29\"}}'; else echo \"err $TOK\" >&2; exit 1; fi\n").unwrap();
        std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o700)).unwrap();

        let hub = GovernorHub::default();
        let mut rx = hub.events_tx.subscribe();
        let qc = FabricQueryClient::with_bin(Some(stub), "[fd10:100::4]:17440", &cred);
        hub.configure_remote_fabric("[fd10:100::4]:17440".into(), qc)
            .await;
        hub.refresh_from_fabric(&FabricClient::with_bin(None, None))
            .await;

        let tele = hub.snapshot_telemetry().await;
        assert!(tele.online && tele.canonical_online);
        assert_eq!(tele.canonical_authority.as_deref(), Some("moiric-canon"));
        assert_eq!(
            tele.canonical_frontiers.get("spindle-node-observability"),
            Some(&51)
        );
        assert_eq!(tele.custody_records, 80);
        let sse_line = rx.try_recv().expect("sse broadcast");
        assert!(
            sse_line.contains("spindle-node-ctrl")
                && !sse_line.contains("super-secret-reader-token-99")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
