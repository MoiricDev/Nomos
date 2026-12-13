//! Dual-host hardware probe (`blade` local + `<2s` non-blocking SSH/Tailscale check on `g15-01`).

use std::fs;
use std::net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs};
use std::path::Path;
use std::process::Command;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::boundaries::repo_root;

#[derive(Serialize)]
struct BladeReport {
    host_id: String,
    data_mount: String,
    data_fstype: Option<String>,
    data_ext4_ok: bool,
    data_visible: bool,
    z3_present: bool,
    kani_present: bool,
}

#[derive(Serialize)]
struct G15Report {
    host_id: String,
    os: String,
    gpu: String,
    user: String,
    targets: Vec<String>,
    active_target: Option<String>,
    ssh_port: u16,
    persistent_staging_dir: String,
    reachable: bool,
    tcp_detail: String,
    elapsed_ms: f64,
    within_2s_budget: bool,
    isolation_spec_present: bool,
}

#[derive(Serialize)]
struct CombinedProbe {
    hosts_config: String,
    blade: Option<BladeReport>,
    g15: Option<G15Report>,
}

pub fn run(host: &str, json_out: bool) -> Result<(), String> {
    let root = repo_root()?;
    let hosts_raw = fs::read_to_string(root.join("workflow/hosts.json"))
        .map_err(|e| format!("failed reading workflow/hosts.json: {e}"))?;
    let cfg: serde_json::Value =
        serde_json::from_str(&hosts_raw).map_err(|e| format!("invalid hosts.json: {e}"))?;
    let probe_script = root.join("workflow/probe-hosts");
    if !probe_script.is_file() {
        return Err("missing workflow/probe-hosts".into());
    }

    let blade = (host == "all" || host == "blade").then(|| probe_blade(&cfg["hosts"]["blade"]));
    let g15 = if host == "all" || host == "g15" {
        Some(probe_g15(&root, &cfg["hosts"]["g15"])?)
    } else {
        None
    };

    let report = CombinedProbe {
        hosts_config: "workflow/hosts.json".into(),
        blade,
        g15,
    };
    if json_out {
        let s = serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?;
        println!("{s}");
    } else {
        if let Some(b) = &report.blade {
            println!(
                "blade ({}) data_mount={} fstype={:?} ext4_ok={} data_visible={} z3={} kani={}",
                b.host_id,
                b.data_mount,
                b.data_fstype,
                b.data_ext4_ok,
                b.data_visible,
                b.z3_present,
                b.kani_present
            );
        }
        if let Some(g) = &report.g15 {
            println!(
                "g15 ({}) os={} gpu={} user={} targets={:?} active={:?} reachable={} elapsed_ms={:.2} (<2s={}) staging={} spec_present={} ({})",
                g.host_id,
                g.os,
                g.gpu,
                g.user,
                g.targets,
                g.active_target,
                g.reachable,
                g.elapsed_ms,
                g.within_2s_budget,
                g.persistent_staging_dir,
                g.isolation_spec_present,
                g.tcp_detail
            );
        }
    }
    Ok(())
}

fn probe_blade(cfg: &serde_json::Value) -> BladeReport {
    let mount = cfg["data_mount"].as_str().unwrap_or("/data");
    let expected_fs = cfg["data_fstype"].as_str().unwrap_or("ext4");
    let mounts = fs::read_to_string("/proc/mounts").unwrap_or_default();
    let fstype = mounts.lines().find_map(|line| {
        let parts: Vec<&str> = line.split_whitespace().collect();
        (parts.len() >= 3 && parts[1] == mount).then(|| parts[2].to_string())
    });
    let data_ext4_ok = fstype.as_deref() == Some(expected_fs);
    let data_visible = Path::new(mount).is_dir();
    let z3_present = Path::new("/usr/bin/z3").is_file() || has_cmd("z3");
    let kani_present = Path::new("/home/kmosoti/.cargo/bin/kani").is_file() || has_cmd("kani");
    BladeReport {
        host_id: cfg["host_id"].as_str().unwrap_or("fedora-blade").into(),
        data_mount: mount.into(),
        data_fstype: fstype,
        data_ext4_ok,
        data_visible,
        z3_present,
        kani_present,
    }
}

fn resolve_ssh_target(alias: &str, default_port: u16) -> (String, u16) {
    let Ok(out) = Command::new("ssh").args(["-G", alias]).output() else {
        return (alias.to_string(), default_port);
    };
    if !out.status.success() {
        return (alias.to_string(), default_port);
    }
    let mut host = alias.to_string();
    let mut port = default_port;
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        if let Some(rest) = line.strip_prefix("hostname ") {
            let trimmed = rest.trim();
            if !trimmed.is_empty() {
                host = trimmed.to_string();
            }
        } else if let Some(rest) = line.strip_prefix("port ")
            && let Ok(parsed) = rest.trim().parse::<u16>()
        {
            port = parsed;
        }
    }
    (host, port)
}

fn probe_endpoint_bounded(host: &str, port: u16, budget: Duration) -> Result<SocketAddr, String> {
    if let Ok(ip) = host.parse::<IpAddr>() {
        let addr = SocketAddr::new(ip, port);
        return TcpStream::connect_timeout(&addr, budget)
            .map(|_| addr)
            .map_err(|e| e.to_string());
    }
    let (tx, rx) = mpsc::channel();
    let target = format!("{host}:{port}");
    thread::spawn(move || {
        let res = match target.to_socket_addrs() {
            Ok(mut addrs) => match addrs.next() {
                Some(addr) => TcpStream::connect_timeout(&addr, budget)
                    .map(|_| addr)
                    .map_err(|e| e.to_string()),
                None => Err("no resolved socket address".to_string()),
            },
            Err(e) => Err(e.to_string()),
        };
        let _ = tx.send(res);
    });
    rx.recv_timeout(budget)
        .unwrap_or_else(|_| Err("non-blocking timeout".to_string()))
}

fn probe_g15(root: &Path, cfg: &serde_json::Value) -> Result<G15Report, String> {
    let targets: Vec<String> = cfg["targets"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .filter(|v: &Vec<String>| !v.is_empty())
        .unwrap_or_else(|| vec!["g15-01-wired".into(), "g15".into()]);
    let default_port = u16::try_from(cfg["ssh_port"].as_u64().unwrap_or(22)).unwrap_or(22);
    let user = cfg["user"]
        .as_str()
        .or_else(|| cfg["ssh_user"].as_str())
        .unwrap_or("kmosoti");
    let spec_rel = cfg["isolation_spec"]
        .as_str()
        .unwrap_or("experiments/X-34/g15-isolation-spec.md");
    let spec_present = root.join(spec_rel).is_file();

    let t0 = Instant::now();
    let mut reachable = false;
    let mut active_target = None;
    let mut active_port = default_port;
    let mut details = Vec::new();
    for alias in &targets {
        let elapsed = t0.elapsed();
        if elapsed >= Duration::from_millis(1400) {
            details.push(format!("{alias}: skipped (budget)"));
            break;
        }
        let rem = Duration::from_millis(1400)
            .saturating_sub(elapsed)
            .min(Duration::from_millis(650));
        let (host, port) = resolve_ssh_target(alias, default_port);
        match probe_endpoint_bounded(&host, port, rem) {
            Ok(addr) => {
                reachable = true;
                active_target = Some(alias.clone());
                active_port = port;
                details.push(format!("{alias}({addr}): connected"));
                break;
            }
            Err(err) => details.push(format!("{alias}({host}:{port}): non-blocking probe: {err}")),
        }
    }
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    Ok(G15Report {
        host_id: cfg["host_id"].as_str().unwrap_or("g15-01").into(),
        os: cfg["os"].as_str().unwrap_or("nixos-26.05").into(),
        gpu: cfg["gpu"]
            .as_str()
            .unwrap_or("RTX 3050 Ti 4 GiB sm_86")
            .into(),
        user: user.into(),
        targets,
        active_target,
        ssh_port: active_port,
        persistent_staging_dir: cfg["persistent_staging_dir"]
            .as_str()
            .unwrap_or("~/.cache/barb-qual")
            .into(),
        reachable,
        tcp_detail: details.join("; "),
        elapsed_ms,
        within_2s_budget: elapsed_ms < 2000.0,
        isolation_spec_present: spec_present,
    })
}

fn has_cmd(cmd: &str) -> bool {
    Command::new("which")
        .arg(cmd)
        .output()
        .is_ok_and(|o| o.status.success())
}
