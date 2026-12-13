//! Modular Governor-controlled UI forwarder registry and zero-bloat async API prober.

use crate::app_tabs::EnvironmentKind;
use crate::services::DeployedService;
use fabric_telemetry::{FabricClient, custody_lag};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::process::Stdio;
use std::time::{Duration, Instant};
use tokio::net::TcpStream;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ForwardMode {
    ServedWebProxy {
        web_url: String,
        api_endpoint: String,
    },
    ApiSynthesizer {
        api_endpoint: String,
        protocol: String,
    },
}

impl ForwardMode {
    pub fn badge(&self) -> &'static str {
        match self {
            Self::ServedWebProxy { .. } => "WEB",
            Self::ApiSynthesizer { .. } => "API",
        }
    }

    pub fn api_uri(&self) -> &str {
        match self {
            Self::ServedWebProxy { api_endpoint, .. }
            | Self::ApiSynthesizer { api_endpoint, .. } => api_endpoint.as_str(),
        }
    }

    pub fn web_url(&self) -> Option<&str> {
        match self {
            Self::ServedWebProxy { web_url, .. } => Some(web_url.as_str()),
            Self::ApiSynthesizer { .. } => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ForwardPriority {
    Critical,
    Standard,
    Background,
}

impl ForwardPriority {
    pub fn label(self) -> &'static str {
        match self {
            Self::Critical => "CRIT",
            Self::Standard => "STD",
            Self::Background => "BG",
        }
    }

    pub fn cycle(self) -> Self {
        match self {
            Self::Critical => Self::Standard,
            Self::Standard => Self::Background,
            Self::Background => Self::Critical,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForwardRoute {
    pub service: DeployedService,
    pub tab_title: String,
    pub mode: ForwardMode,
    pub priority: ForwardPriority,
    pub cache_ttl_ms: u64,
    pub timeout_ms: u64,
    pub api_methods: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GovernorForwardDecision {
    AllowLive { timeout_ms: u64 },
    ServeCached { reason: &'static str },
    ShedToDeclarative { reason: &'static str },
}

#[derive(Debug, Clone, Default)]
pub struct ServiceProbeResult {
    pub reachable: bool,
    pub verdict: String,
    pub summary: String,
    pub latency_us: u64,
    pub detail_lines: Vec<(String, String)>,
    pub checked_at_ms: u64,
}

/// Modular registry of Governor-managed routes configurable via `GREEN_INFRA_UI_ROUTES`.
#[derive(Debug, Clone)]
pub struct UiForwarderRegistry {
    routes: BTreeMap<DeployedService, ForwardRoute>,
}

impl Default for UiForwarderRegistry {
    fn default() -> Self {
        let env = match std::env::var("GREEN_INFRA_ENV").ok().as_deref() {
            Some("moiric" | "live" | "gcp") => EnvironmentKind::Live,
            _ => EnvironmentKind::Host,
        };
        let mut reg = Self::for_env(env);
        if let Ok(raw) = std::env::var("GREEN_INFRA_UI_ROUTES")
            && let Ok(overrides) = serde_json::from_str::<Vec<ForwardRoute>>(&raw)
        {
            for r in overrides {
                reg.routes.insert(r.service, r);
            }
        }
        reg
    }
}

impl UiForwarderRegistry {
    pub fn from_routes(list: Vec<ForwardRoute>) -> Self {
        let mut routes = BTreeMap::new();
        for r in list {
            routes.insert(r.service, r);
        }
        Self { routes }
    }

    pub fn for_env(env: EnvironmentKind) -> Self {
        Self::from_routes(routes_for_env(env))
    }

    pub fn route_for(&self, svc: DeployedService) -> &ForwardRoute {
        self.routes
            .get(&svc)
            .or_else(|| self.routes.get(&DeployedService::ControlPlane))
            .expect("default routes populate ControlPlane")
    }

    pub fn route_for_env(&self, env: EnvironmentKind, svc: DeployedService) -> ForwardRoute {
        routes_for_env(env)
            .into_iter()
            .find(|r| r.service == svc)
            .unwrap_or_else(|| self.route_for(svc).clone())
    }

    pub fn all_routes(&self) -> Vec<&ForwardRoute> {
        self.routes.values().collect()
    }

    pub fn cycle_priority(&mut self, svc: DeployedService) {
        if let Some(r) = self.routes.get_mut(&svc) {
            r.priority = r.priority.cycle();
        }
    }
}

pub fn default_routes() -> Vec<ForwardRoute> {
    routes_for_env(EnvironmentKind::Host)
}

/// Environment-aware routes distinguishing `Live · moiric` (wg0 IPv6 mesh) vs `Live · host` (loopback).
pub fn routes_for_env(env: EnvironmentKind) -> Vec<ForwardRoute> {
    match env {
        EnvironmentKind::Live => vec![
            route_web(
                DeployedService::ControlPlane,
                "Ctrl · moiric",
                "http://[fd10:100::1]:8080/",
                "http://[fd10:100::1]:8080/v1/governor",
                ForwardPriority::Critical,
                (2_500, 800),
                &[
                    "GET /v1/snapshot",
                    "GET /v1/governor",
                    "GET /v1/telemetry",
                    "POST /v1/leases",
                ],
            ),
            route_api(
                DeployedService::FabricO11y,
                "Fabric · moiric",
                "fabric://[fd10:100::4]:17440/progress",
                "fabric-query",
                ForwardPriority::Critical,
                (4_000, 1_000),
                &[
                    "fabric-query progress",
                    "node-ctrl /v1/telemetry",
                    "wg0 :17440 TCP wire",
                ],
            ),
            route_api(
                DeployedService::VcsStorage,
                "VCS · moiric",
                "http://[fd10:100::2]:8081/v1/stats",
                "http-v1",
                ForwardPriority::Standard,
                (5_000, 800),
                &[
                    "GET /v1/stats",
                    "POST /v1/flush",
                    "GET /v1/refs/{repo}",
                    "GET /v1/blobs/{hash}",
                ],
            ),
            route_api(
                DeployedService::WireGuard,
                "WG0 Mesh",
                "wg://fd10:100::/64:51820",
                "sysfs+spec",
                ForwardPriority::Standard,
                (6_000, 300),
                &[
                    "wg0 peer matrix",
                    "MTU 1360 / 80B framing",
                    "IPv6 ULA routing",
                ],
            ),
            route_api(
                DeployedService::Ci,
                "Spot CI Queue",
                "http://[fd10:100::1]:8080/health",
                "http-v1",
                ForwardPriority::Background,
                (5_000, 800),
                &[
                    "POST /v1/ci/push",
                    "ChangeId superseding",
                    "Batch Spot e2-standard-4",
                ],
            ),
            route_api(
                DeployedService::StorageMem,
                "Cluster Storage",
                "http://[fd10:100::1]:8080/v1/telemetry",
                "http-v1",
                ForwardPriority::Standard,
                (3_000, 800),
                &[
                    "30G observability-data",
                    "20G vcs-data",
                    "wg0 canonical frontiers",
                ],
            ),
            route_api(
                DeployedService::Agent,
                "Agent Sandbox",
                "metron://fd10:100::3/sandbox",
                "metron-abi",
                ForwardPriority::Background,
                (8_000, 300),
                &[
                    "metron-jail --unshare-all",
                    "lease revocation 401",
                    "allow_llm_secrets=false",
                ],
            ),
        ],
        EnvironmentKind::Host | EnvironmentKind::Testing => vec![
            route_web(
                DeployedService::ControlPlane,
                "Ctrl · WASM",
                "http://[::1]:8080/",
                "http://[::1]:8080/v1/governor",
                ForwardPriority::Critical,
                (2_500, 500),
                &[
                    "GET /v1/snapshot",
                    "GET /v1/governor",
                    "GET /v1/ui/routes",
                    "POST /v1/leases",
                ],
            ),
            route_api(
                DeployedService::FabricO11y,
                "Fabric Studio",
                "fabric://[fd10:100::4]:17440/custody",
                "fabric-cli",
                ForwardPriority::Critical,
                (4_000, 800),
                &[
                    "fabric snapshot --json",
                    "fabric custody --json",
                    "fabric blame --json",
                    "fabric drift --json",
                ],
            ),
            route_api(
                DeployedService::VcsStorage,
                "VCS Explorer",
                "http://[::1]:8081/v1/stats",
                "http-v1",
                ForwardPriority::Standard,
                (5_000, 500),
                &[
                    "GET /v1/stats",
                    "POST /v1/flush",
                    "GET /v1/refs/{repo}",
                    "GET /v1/blobs/{hash}",
                ],
            ),
            route_api(
                DeployedService::WireGuard,
                "WG0 Mesh",
                "wg://fd10:100::/64:51820",
                "sysfs+spec",
                ForwardPriority::Standard,
                (6_000, 300),
                &[
                    "wg0 peer matrix",
                    "MTU 1360 / 80B framing",
                    "IPv6 ULA routing",
                ],
            ),
            route_api(
                DeployedService::Ci,
                "Spot CI Queue",
                "http://[::1]:8080/v1/ci/push",
                "http-v1",
                ForwardPriority::Background,
                (5_000, 450),
                &[
                    "POST /v1/ci/push",
                    "ChangeId superseding",
                    "Batch Spot e2-standard-4",
                ],
            ),
            route_api(
                DeployedService::StorageMem,
                "Host Storage",
                "procfs://localhost/meminfo+psi",
                "procfs",
                ForwardPriority::Standard,
                (3_000, 200),
                &[
                    "/proc/meminfo",
                    "/proc/pressure/{cpu,mem,io}",
                    "zram + mounts",
                ],
            ),
            route_api(
                DeployedService::Agent,
                "Agent Sandbox",
                "metron://fd10:100::3/sandbox",
                "metron-abi",
                ForwardPriority::Background,
                (8_000, 300),
                &[
                    "metron-jail --unshare-all",
                    "lease revocation 401",
                    "allow_llm_secrets=false",
                ],
            ),
        ],
    }
}

fn route_web(
    svc: DeployedService,
    tab_title: &str,
    web_url: &str,
    api_endpoint: &str,
    priority: ForwardPriority,
    timing_ms: (u64, u64),
    methods: &[&str],
) -> ForwardRoute {
    ForwardRoute {
        service: svc,
        tab_title: tab_title.into(),
        mode: ForwardMode::ServedWebProxy {
            web_url: web_url.into(),
            api_endpoint: api_endpoint.into(),
        },
        priority,
        cache_ttl_ms: timing_ms.0,
        timeout_ms: timing_ms.1,
        api_methods: methods.iter().map(|s| (*s).to_owned()).collect(),
    }
}

fn route_api(
    svc: DeployedService,
    tab_title: &str,
    api_endpoint: &str,
    protocol: &str,
    priority: ForwardPriority,
    timing_ms: (u64, u64),
    methods: &[&str],
) -> ForwardRoute {
    ForwardRoute {
        service: svc,
        tab_title: tab_title.into(),
        mode: ForwardMode::ApiSynthesizer {
            api_endpoint: api_endpoint.into(),
            protocol: protocol.into(),
        },
        priority,
        cache_ttl_ms: timing_ms.0,
        timeout_ms: timing_ms.1,
        api_methods: methods.iter().map(|s| (*s).to_owned()).collect(),
    }
}

fn split_http_uri(uri: &str) -> Option<(&str, &str)> {
    let rest = uri.strip_prefix("http://")?;
    match rest.find('/') {
        Some(idx) => Some((&rest[..idx], &rest[idx..])),
        None => Some((rest, "/")),
    }
}

/// Zero-bloat async Governor UI forwarder probing environment-routed APIs & procfs cleanly.
pub async fn forward_service_probe(route: ForwardRoute, timeout_ms: u64) -> ServiceProbeResult {
    let started = Instant::now();
    let timeout = Duration::from_millis(timeout_ms.clamp(100, 2_000));
    let mut res = match route.service {
        DeployedService::ControlPlane => {
            let (addr, path) =
                split_http_uri(route.mode.api_uri()).unwrap_or(("[::1]:8080", "/v1/governor"));
            probe_http_json(addr, path, timeout).await
        }
        DeployedService::VcsStorage => {
            let (addr, path) =
                split_http_uri(route.mode.api_uri()).unwrap_or(("[::1]:8081", "/v1/stats"));
            probe_http_json(addr, path, timeout).await
        }
        DeployedService::Ci => {
            let (addr, _) =
                split_http_uri(route.mode.api_uri()).unwrap_or(("[::1]:8080", "/health"));
            probe_http_json(addr, "/health", timeout).await
        }
        DeployedService::StorageMem => match split_http_uri(route.mode.api_uri()) {
            Some((addr, path)) => probe_http_json(addr, path, timeout).await,
            None => probe_host_procfs(),
        },
        DeployedService::WireGuard => probe_wg0_sysfs(),
        DeployedService::FabricO11y => probe_fabric_cli().await,
        DeployedService::Agent => probe_bwrap_sandbox(),
        DeployedService::All => ServiceProbeResult {
            reachable: true,
            verdict: "LOCAL".into(),
            summary: "Cockpit root ready".into(),
            ..Default::default()
        },
    };
    res.latency_us = started.elapsed().as_micros().min(u128::from(u64::MAX)) as u64;
    if res.verdict.is_empty() {
        res.verdict = if res.reachable {
            "LIVE".into()
        } else {
            "OFFLINE".into()
        };
    }
    res
}

pub fn mock_probe_result(route: &ForwardRoute) -> ServiceProbeResult {
    ServiceProbeResult {
        reachable: true,
        verdict: "MOCK".into(),
        summary: format!(
            "{} · {} simulated API ready",
            route.tab_title,
            route.mode.api_uri()
        ),
        latency_us: 120,
        detail_lines: vec![
            (
                "Route".into(),
                format!("{} ({})", route.mode.badge(), route.priority.label()),
            ),
            ("Endpoint".into(), route.mode.api_uri().to_owned()),
        ],
        checked_at_ms: 0,
    }
}

pub fn open_external_url(url: &str) {
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return;
    }
    let _ = std::process::Command::new("xdg-open")
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

async fn probe_http_json(addr: &str, path: &str, timeout: Duration) -> ServiceProbeResult {
    let fut = async {
        let stream = TcpStream::connect(addr)
            .await
            .map_err(|e| format!("{addr} offline ({e})"))?;
        let req = format!("GET {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n");
        let bytes = req.as_bytes();
        let mut written = 0usize;
        while written < bytes.len() {
            stream.writable().await.map_err(|e| e.to_string())?;
            match stream.try_write(&bytes[written..]) {
                Ok(0) => return Err("socket closed on write".into()),
                Ok(n) => written += n,
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => continue,
                Err(e) => return Err(e.to_string()),
            }
        }
        let mut buf = Vec::with_capacity(4096);
        let mut tmp = [0u8; 2048];
        while buf.len() < 32_768 {
            stream.readable().await.map_err(|e| e.to_string())?;
            match stream.try_read(&mut tmp) {
                Ok(0) => break,
                Ok(n) => buf.extend_from_slice(&tmp[..n]),
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => continue,
                Err(e) => return Err(e.to_string()),
            }
        }
        let raw = String::from_utf8_lossy(&buf);
        Ok::<_, String>(
            raw.split_once("\r\n\r\n")
                .map_or("", |(_, b)| b.trim())
                .to_owned(),
        )
    };
    match tokio::time::timeout(timeout, fut).await {
        Ok(Ok(body)) => {
            let mut details = vec![("Endpoint".into(), format!("http://{addr}{path}"))];
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&body)
                && let Some(obj) = val.as_object()
            {
                for (k, v) in obj.iter().take(4) {
                    details.push((k.clone(), compact_json_val(v)));
                }
            }
            ServiceProbeResult {
                reachable: true,
                verdict: "LIVE".into(),
                summary: format!("Connected http://{addr}{path}"),
                detail_lines: details,
                ..Default::default()
            }
        }
        Ok(Err(err)) => ServiceProbeResult {
            reachable: false,
            verdict: "OFFLINE".into(),
            summary: err,
            detail_lines: vec![(
                "Start Hint".into(),
                "systemctl --user start green-infra-ctrl.service".into(),
            )],
            ..Default::default()
        },
        Err(_) => ServiceProbeResult {
            reachable: false,
            verdict: "TIMEOUT".into(),
            summary: format!("Timeout querying http://{addr}{path}"),
            ..Default::default()
        },
    }
}

fn compact_json_val(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Array(a) => format!("{} items", a.len()),
        _ => v.to_string(),
    }
}

fn probe_host_procfs() -> ServiceProbeResult {
    let mem = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let grab = |k: &str| {
        mem.lines().find_map(|l| {
            l.strip_prefix(k)?
                .split_whitespace()
                .next()
                .and_then(|n| n.parse::<u64>().ok())
        })
    };
    let (tot, avail, swap) = (
        grab("MemTotal:").unwrap_or(0) / 1024,
        grab("MemAvailable:").unwrap_or(0) / 1024,
        grab("SwapTotal:").unwrap_or(0) / 1024,
    );
    ServiceProbeResult {
        reachable: tot > 0,
        verdict: "LIVE".into(),
        summary: format!("Host procfs: {avail} MiB free / {tot} MiB RAM · swap {swap} MiB"),
        detail_lines: vec![
            ("MemTotal".into(), format!("{tot} MiB")),
            ("MemAvailable".into(), format!("{avail} MiB")),
            ("SwapTotal".into(), format!("{swap} MiB")),
        ],
        ..Default::default()
    }
}

fn probe_wg0_sysfs() -> ServiceProbeResult {
    let state = std::fs::read_to_string("/sys/class/net/wg0/operstate").ok();
    let mtu = std::fs::read_to_string("/sys/class/net/wg0/mtu").ok();
    match (state, mtu) {
        (Some(s), Some(m)) => ServiceProbeResult {
            reachable: true,
            verdict: "LIVE".into(),
            summary: format!("Local wg0 {} (MTU {})", s.trim(), m.trim()),
            ..Default::default()
        },
        _ => ServiceProbeResult {
            reachable: false,
            verdict: "SPEC".into(),
            summary: "No local wg0 iface — showing cluster IPv6 mesh spec (MTU 1360)".into(),
            ..Default::default()
        },
    }
}

async fn probe_fabric_cli() -> ServiceProbeResult {
    let fc = FabricClient::detect(None);
    if !fc.is_available() {
        return ServiceProbeResult {
            reachable: false,
            verdict: "OFFLINE".into(),
            summary: "fabric binary not detected in PATH".into(),
            ..Default::default()
        };
    }
    let b = fc.collect_fast().await;
    let lag = b.custody.as_ref().map_or(0, custody_lag);
    ServiceProbeResult {
        reachable: b.online,
        verdict: if b.online { "LIVE" } else { "OFFLINE" }.into(),
        summary: format!("{} (custody lag={lag})", b.source_desc),
        ..Default::default()
    }
}

fn probe_bwrap_sandbox() -> ServiceProbeResult {
    let ok = std::path::Path::new("/usr/bin/bwrap").exists();
    ServiceProbeResult {
        reachable: ok,
        verdict: if ok { "READY" } else { "MISSING" }.into(),
        summary: if ok {
            "/usr/bin/bwrap present — --unshare-all sandbox ready".into()
        } else {
            "/usr/bin/bwrap missing on host".into()
        },
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn environment_routes_distinguish_live_moiric_and_host_with_17440_port() {
        let moiric = UiForwarderRegistry::for_env(EnvironmentKind::Live);
        let host = UiForwarderRegistry::for_env(EnvironmentKind::Host);
        assert_eq!(
            moiric
                .route_for(DeployedService::ControlPlane)
                .mode
                .api_uri(),
            "http://[fd10:100::1]:8080/v1/governor"
        );
        assert_eq!(
            host.route_for(DeployedService::ControlPlane).mode.api_uri(),
            "http://[::1]:8080/v1/governor"
        );
        assert!(
            moiric
                .route_for(DeployedService::FabricO11y)
                .mode
                .api_uri()
                .contains(":17440")
        );
        assert!(
            host.route_for(DeployedService::FabricO11y)
                .mode
                .api_uri()
                .contains(":17440")
        );
        assert_eq!(
            split_http_uri("http://[fd10:100::1]:8080/v1/governor"),
            Some(("[fd10:100::1]:8080", "/v1/governor"))
        );
    }
}
