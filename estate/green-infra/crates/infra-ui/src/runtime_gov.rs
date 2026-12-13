use fabric_telemetry::{FabricBlame, FabricClient, mock_fabric_bundle};
use iced::{Subscription, Task, keyboard, time, window};
use infra_ui::backend::{AnyBackend, InfraBackend, RemoteHttpBackend};
use infra_ui::local_backend::LocalSubstrateBackend;
use infra_ui::mock_backend::MockBackend;
use infra_ui::model::Message;
use infra_ui::model_governor::HostPressureSample;
#[cfg(feature = "quic-remote")]
use infra_ui::quic_backend::RemoteQuicBackend;
use std::sync::Arc;
use std::time::Duration;

pub(crate) fn build_backend(
    project: &str,
    mock: bool,
    endpoint: Option<&str>,
    local_notes: &LocalSubstrateBackend,
) -> Arc<AnyBackend> {
    if mock {
        return Arc::new(AnyBackend::Mock(MockBackend::new(project)));
    }
    let Some(url) = endpoint else {
        return Arc::new(AnyBackend::Local(local_notes.clone()));
    };
    #[cfg(feature = "quic-remote")]
    if url.starts_with("quic://")
        && let Ok(quic) = RemoteQuicBackend::new(url)
    {
        return Arc::new(AnyBackend::Quic(quic));
    }
    match RemoteHttpBackend::new(url) {
        Ok(remote) => Arc::new(AnyBackend::Remote(remote)),
        Err(_) => Arc::new(AnyBackend::Local(local_notes.clone())),
    }
}

pub(crate) fn handle_keyboard_event(event: keyboard::Event) -> Option<Message> {
    match event {
        keyboard::Event::KeyPressed { key, modifiers, .. } => {
            Some(Message::KeyPressed(key, modifiers))
        }
        _ => None,
    }
}

pub(crate) fn window_focus_subscription() -> Subscription<Message> {
    window::events().filter_map(|(_id, event)| match event {
        window::Event::Focused => Some(Message::WindowFocused(true)),
        window::Event::Unfocused => Some(Message::WindowFocused(false)),
        _ => None,
    })
}

pub(crate) fn host_pressure_subscription() -> Subscription<Message> {
    time::every(Duration::from_secs(4))
        .filter_map(|_| read_host_pressure().map(Message::HostPressureSampled))
}

/// Zero-subprocess Linux procfs memory + PSI sensor for contention-aware adaptive cadence.
pub(crate) fn read_host_pressure() -> Option<HostPressureSample> {
    let meminfo = std::fs::read_to_string("/proc/meminfo").ok()?;
    let total = parse_meminfo_kib(&meminfo, "MemTotal:")?;
    let avail = parse_meminfo_kib(&meminfo, "MemAvailable:").unwrap_or(total);
    let psi_cpu = read_psi_avg10_permille("/proc/pressure/cpu");
    let psi_mem = read_psi_avg10_permille("/proc/pressure/memory");
    let psi_io = read_psi_avg10_permille("/proc/pressure/io");
    Some(HostPressureSample {
        mem_used_kib: total.saturating_sub(avail),
        mem_limit_kib: total.max(1),
        psi_cpu,
        psi_mem,
        psi_io,
    })
}

fn parse_meminfo_kib(body: &str, key: &str) -> Option<u64> {
    body.lines().find_map(|line| {
        let rest = line.strip_prefix(key)?;
        rest.split_whitespace().next()?.parse::<u64>().ok()
    })
}

fn read_psi_avg10_permille(path: &str) -> u16 {
    let Ok(body) = std::fs::read_to_string(path) else {
        return 0;
    };
    let Some(some_line) = body.lines().find(|l| l.starts_with("some ")) else {
        return 0;
    };
    for tok in some_line.split_whitespace() {
        if let Some(val_str) = tok.strip_prefix("avg10=")
            && let Ok(pct) = val_str.parse::<f32>()
        {
            return (pct * 10.0).round().clamp(0.0, 1000.0) as u16;
        }
    }
    0
}

pub(crate) fn spawn_runbook(b: Arc<AnyBackend>, urn: String) -> Task<Message> {
    Task::perform(
        async move { (urn.clone(), b.load_runbook(urn).await) },
        |(u, body)| Message::RunbookLoaded(u, body),
    )
}

pub(crate) fn spawn_fabric_history(fc: Arc<FabricClient>) -> Task<Message> {
    Task::perform(
        async move { fc.try_query_mem_history().await },
        Message::FabricHistoryLoaded,
    )
}

pub(crate) fn spawn_fabric_collect(
    fc: Arc<FabricClient>,
    with_history: bool,
    fast_only: bool,
) -> Task<Message> {
    Task::perform(
        async move {
            let mut b = if fast_only {
                fc.collect_fast().await
            } else {
                fc.collect().await
            };
            if with_history && b.online {
                match fc.try_query_mem_history().await {
                    Ok(hist) if !hist.is_empty() => b.metric_series = hist,
                    Ok(_) => {}
                    Err(e) => b.warnings.push(format!("query_mem_history: {e}")),
                }
            }
            Box::new(b)
        },
        Message::FabricLoaded,
    )
}

pub(crate) fn mock_blame_for(resource: &str) -> FabricBlame {
    let mut b = mock_fabric_bundle().blame_memory.unwrap_or_default();
    b.resource = resource.to_owned();
    if resource == "cpu" {
        b.unit_label = "usec".into();
        b.pressure_summary = "cpu.some.avg10=9.08 (mock)".into();
        for e in &mut b.entries {
            e.unit_label = "usec".into();
        }
    } else if resource != "memory" {
        b.pressure_summary = format!("{resource} pressure snapshot (mock)");
    }
    b
}
