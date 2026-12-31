//! Frozen black-box CLI oracle for ADR 0040: `nomos-ctl capabilities` introspection
//! and 1:1 composable Unix `stdin` (`--input -`) -> `stdout` JSON pipelines across all
//! twelve active capabilities in `docs/architecture/capabilities.toml`.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

fn nomos_ctl_bin() -> &'static str {
    env!("CARGO_BIN_EXE_nomos-ctl")
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn run_ctl_raw(args: &[&str], stdin_bytes: Option<&[u8]>) -> Output {
    let mut cmd = Command::new(nomos_ctl_bin());
    cmd.args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
    if stdin_bytes.is_some() {
        cmd.stdin(Stdio::piped());
    }
    let mut child = cmd.spawn().expect("spawn nomos-ctl");
    let writer = stdin_bytes.map(|bytes| {
        let mut handle = child.stdin.take().expect("stdin pipe");
        let owned = bytes.to_vec();
        std::thread::spawn(move || {
            if let Err(err) = handle.write_all(&owned) {
                assert_eq!(
                    err.kind(),
                    std::io::ErrorKind::BrokenPipe,
                    "unexpected stdin write error: {err}"
                );
            }
        })
    });
    let output = child.wait_with_output().expect("wait nomos-ctl");
    if let Some(handle) = writer {
        handle.join().expect("join stdin writer thread");
    }
    output
}

fn run_ctl_json(args: &[&str], stdin_json: Option<&Value>, expected_code: i32) -> Value {
    let payload = stdin_json.map(|v| serde_json::to_vec(v).expect("encode stdin JSON"));
    let out = run_ctl_raw(args, payload.as_deref());
    assert_eq!(
        out.status.code(),
        Some(expected_code),
        "nomos-ctl {:?} exited with {:?} (expected {expected_code})\nstdout={}\nstderr={}",
        args,
        out.status.code(),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    if expected_code == 0 || expected_code == 3 {
        assert!(
            out.stderr.is_empty(),
            "nomos-ctl {:?} wrote unexpected stderr on code {expected_code}: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
    }
    serde_json::from_slice(&out.stdout).expect("valid JSON on stdout")
}

fn parse_registry_active_capabilities() -> BTreeMap<String, (String, String, String)> {
    let path = repo_root().join("docs/architecture/capabilities.toml");
    let raw = fs::read_to_string(&path).expect("read capabilities.toml");
    let mut current: Option<String> = None;
    let mut owner = String::new();
    let mut status = String::new();
    let mut api_surface = String::new();
    let mut cli_command = String::new();
    let mut out = BTreeMap::new();

    let flush = |out: &mut BTreeMap<String, (String, String, String)>,
                 cur: &mut Option<String>,
                 owner: &mut String,
                 status: &mut String,
                 api: &mut String,
                 cli: &mut String| {
        if let Some(id) = cur.take()
            && status == "active"
        {
            out.insert(id, (owner.clone(), api.clone(), cli.clone()));
        }
        owner.clear();
        status.clear();
        api.clear();
        cli.clear();
    };

    for line in raw.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed
            .strip_prefix("[capabilities.")
            .and_then(|s| s.strip_suffix(']'))
        {
            flush(
                &mut out,
                &mut current,
                &mut owner,
                &mut status,
                &mut api_surface,
                &mut cli_command,
            );
            current = Some(rest.to_owned());
        } else if let Some((k, v)) = trimmed.split_once('=') {
            let key = k.trim();
            let val = v.trim().trim_matches('"').to_owned();
            match key {
                "owner" => owner = val,
                "status" => status = val,
                "api_surface" => api_surface = val,
                "cli_command" => cli_command = val,
                _ => {}
            }
        }
    }
    flush(
        &mut out,
        &mut current,
        &mut owner,
        &mut status,
        &mut api_surface,
        &mut cli_command,
    );
    out
}

#[test]
fn capabilities_manifest_matches_all_twelve_active_registry_entries() {
    let expected = parse_registry_active_capabilities();
    assert_eq!(expected.len(), 20);

    let json_manifest = run_ctl_json(&["capabilities", "--format", "json"], None, 0);
    let caps = json_manifest["capabilities"]
        .as_array()
        .expect("capabilities array");
    assert_eq!(caps.len(), 20);

    let mut reported = BTreeMap::new();
    for entry in caps {
        let id = entry["id"].as_str().expect("id").to_owned();
        let owner = entry["owner"].as_str().expect("owner").to_owned();
        let api_surface = entry["api_surface"]
            .as_str()
            .expect("api_surface")
            .to_owned();
        let cli_command = entry["cli_command"]
            .as_str()
            .expect("cli_command")
            .to_owned();
        let complexity = entry["complexity"].as_str().expect("complexity");
        assert!(!complexity.is_empty());
        reported.insert(id, (owner, api_surface, cli_command));
    }
    assert_eq!(reported, expected);

    // Default format auto-selects JSON when piped (non-TTY).
    let piped_default = run_ctl_json(&["capabilities"], None, 0);
    assert_eq!(piped_default, json_manifest);

    // NDJSON mode emits exactly 20 JSON lines.
    let ndjson_out = run_ctl_raw(&["capabilities", "--format", "ndjson"], None);
    assert_eq!(ndjson_out.status.code(), Some(0));
    let ndjson_text = String::from_utf8(ndjson_out.stdout).expect("utf8");
    let lines: Vec<&str> = ndjson_text.lines().collect();
    assert_eq!(lines.len(), 20);
    for line in lines {
        let row: Value = serde_json::from_str(line).expect("valid ndjson row");
        assert!(expected.contains_key(row["id"].as_str().expect("row id")));
    }

    // Text mode emits human-readable capability summaries including ADR 0041, ADR 0043, ADR 0044, and observability surfaces.
    let text_out = run_ctl_raw(&["capabilities", "--format", "text"], None);
    assert_eq!(text_out.status.code(), Some(0));
    let text_body = String::from_utf8(text_out.stdout).expect("utf8");
    assert!(text_body.contains("halda-edge-placement"));
    assert!(text_body.contains("silicon-governor"));
    assert!(text_body.contains("cold-slab-admission"));
    assert!(text_body.contains("megakernel-occupancy-guard"));
    assert!(text_body.contains("edge-silicon-governor"));
    assert!(text_body.contains("mesh-endpoint-admission"));
    assert!(text_body.contains("moiric-ratchet-and-realm-custody"));
    assert!(text_body.contains("observability-evidence-barrier"));
}

#[test]
fn halda_plan_three_tier_accepts_native_and_signet_topology_stdin() {
    let mib: u64 = 1_048_576;

    // Native Nomos payload -> exit 0.
    let native_ok = json!({
        "budget": {
            "t0_vram_budget_bytes": 4096 * mib,
            "t1_ram_budget_bytes": 7270 * mib,
            "t1_os_headroom_bytes": 1536 * mib,
            "t2_nvme_budget_bytes": 65536 * mib,
            "nvme_odirect_mib_per_s": 3359,
            "nvme_base_latency_us": 120,
            "layer0_1_gpu_compute_us": 2500
        },
        "workload": {
            "t0_trunk_and_attention_bytes": 2400 * mib,
            "t0_mtp_head_bytes": 256 * mib,
            "t0_hot_experts_bytes": 512 * mib,
            "t1_expert_pool_bytes": 4096 * mib,
            "t1_expert_count": 32,
            "t2_engram_slab_bytes": 4096 * mib,
            "t2_cold_experts_bytes": 2048 * mib,
            "engram_vram_bytes": 0,
            "engram_ram_bytes": 0,
            "engram_step0_read_bytes": 2 * mib
        }
    });
    let plan = run_ctl_json(
        &[
            "halda",
            "plan-three-tier",
            "--input",
            "-",
            "--format",
            "json",
        ],
        Some(&native_ok),
        0,
    );
    assert_eq!(plan["ok"], true);
    assert_eq!(plan["engram_vram_bytes"], 0);
    assert_eq!(plan["engram_ram_bytes"], 0);
    assert_eq!(plan["t1_expert_count"], 32);
    assert!(plan["step0_engram_prefetch_us"].as_u64().expect("prefetch") < 2500);

    // Signet topology JSON shape -> exit 0.
    let signet_topology = json!({
        "tier_budget": {
            "t0_vram_budget_bytes": 4096 * mib,
            "t1_host_total_avail_bytes": 7270 * mib,
            "t1_min_headroom_bytes": 1536 * mib,
            "t2_nvme_budget_bytes": 65536 * mib
        },
        "tier_placement": {
            "backbone_and_kv_t0_bytes": 2400 * mib,
            "mtp_head_t0_bytes": 256 * mib,
            "hot_experts_t0_bytes": 512 * mib,
            "warm_experts_t1_bytes": 4096 * mib,
            "warm_experts_t1_count": 32,
            "engram_t2_slab_bytes": 4096 * mib,
            "cold_experts_t2_bytes": 2048 * mib,
            "engram_t1_cache_bytes": 0
        },
        "engram_step0_read_bytes": 2 * mib,
        "layer0_1_gpu_compute_us": 2500
    });
    let signet_plan = run_ctl_json(
        &["halda", "plan-three-tier", "--input", "-"],
        Some(&signet_topology),
        0,
    );
    assert_eq!(signet_plan["ok"], true);
    assert_eq!(
        signet_plan["t0_vram_used_bytes"],
        plan["t0_vram_used_bytes"]
    );
    assert_eq!(signet_plan["engram_ram_bytes"], 0);

    // Rejection case (Engram leaks into RAM via Signet `engram_t1_cache_bytes`) -> exit 3 with JSON.
    let mut bad_signet = signet_topology.clone();
    bad_signet["tier_placement"]["engram_t1_cache_bytes"] = json!(4096);
    let rejected = run_ctl_json(
        &["halda", "plan-three-tier", "--input", "-"],
        Some(&bad_signet),
        3,
    );
    assert_eq!(rejected["ok"], false);
    assert_eq!(rejected["error_code"], "engram_not_tier2_only");

    // Multi-node Halda-DP placement via stdin (including wg-nomos wireguard_overlay; rejects tailscale_overlay).
    let edge_req = json!({
        "max_stage_rtt_us": 1500,
        "nodes": [
            {
                "node_id": 1,
                "ram_budget_bytes": 4096 * mib,
                "link_kind": "local_pcie",
                "rtt_us": 10,
                "bandwidth_mb_per_s": 6000,
                "psi_some_bps": 100,
                "psi_yield_threshold_bps": 2000,
                "compute_us_per_mib": 50
            },
            {
                "node_id": 2,
                "ram_budget_bytes": 4096 * mib,
                "link_kind": "wireguard_overlay",
                "rtt_us": 800,
                "bandwidth_mb_per_s": 250,
                "psi_some_bps": 100,
                "psi_yield_threshold_bps": 2000,
                "compute_us_per_mib": 90
            }
        ],
        "layers": [{
            "layer_idx": 0,
            "weight_bytes": 256 * mib,
            "activation_bytes": 65536
        }]
    });
    let edge_res = run_ctl_json(&["halda", "plan", "--input", "-"], Some(&edge_req), 0);
    assert_eq!(edge_res["ok"], true);
    assert_eq!(edge_res["total_layers_placed"], 1);

    let mut legacy_ts_req = edge_req.clone();
    legacy_ts_req["nodes"][1]["link_kind"] = json!("tailscale_overlay");
    assert_eq!(
        run_ctl_raw(
            &["halda", "plan", "--input", "-"],
            Some(legacy_ts_req.to_string().as_bytes()),
        )
        .status
        .code(),
        Some(2),
        "legacy tailscale_overlay link_kind must be rejected with usage exit 2"
    );
}

#[test]
fn silicon_preflight_and_govern_accept_anvil_lockout_and_step_ratchet_via_stdin() {
    let mib: u64 = 1_048_576;

    // Admitted Anvil-style lockout probe JSON -> exit 0.
    let anvil_probe_ok = json!({
        "gpu_arch": "sm_86",
        "tensor_precision": "int8_accum_int32",
        "bar1_bytes": 4096 * mib,
        "vram_bytes": 4096 * mib,
        "installed_physical_ram_bytes": 8192 * mib,
        "usable_os_ram_bytes": 7270 * mib,
        "max_tolerated_bios_reserved_bytes": 512 * mib,
        "amd_pstate_epp": "performance"
    });
    let ok = run_ctl_json(
        &["silicon", "preflight", "--input", "-"],
        Some(&anvil_probe_ok),
        0,
    );
    assert_eq!(ok["admitted_for_inference"], true);
    assert_eq!(ok["assessment"], "satisfied");
    assert_eq!(ok["bar1_matches_vram"], true);
    assert_eq!(ok["bios_uma_ram_stolen"], true);

    // Throttled FP16->FP32 on sm_86 -> exit 3 with structured recommendation.
    let mut throttled = anvil_probe_ok.clone();
    throttled["tensor_precision"] = json!("fp16_accum_fp32");
    let rej = run_ctl_json(
        &["silicon", "preflight", "--input", "-"],
        Some(&throttled),
        3,
    );
    assert_eq!(rej["admitted_for_inference"], false);
    assert_eq!(rej["sm86_fp16_fp32_throttled"], true);
    assert_eq!(
        rej["recommended_precision"],
        "int8_accum_int32_or_fp16_accum_fp16"
    );

    // Missing BAR1 telemetry -> Indeterminate (N13) -> exit 3.
    let mut missing = anvil_probe_ok.clone();
    missing["bar1_bytes"] = Value::Null;
    let indet = run_ctl_json(&["silicon", "preflight", "--input", "-"], Some(&missing), 3);
    assert_eq!(indet["admitted_for_inference"], false);
    assert_eq!(indet["assessment"], "indeterminate");

    // Silicon governor healthy HybridMoE -> exit 0.
    let gov_ok_in = json!({
        "requested_phase": "hybrid_moe",
        "smu_pm_table_version": 0x0040_0005u32,
        "smu_clocks": {
            "fclk_mhz": 1600,
            "uclk_mhz": 1600,
            "mclk_mhz": 1600,
            "socclk_mhz": 1200
        },
        "observed_sm_clock_mhz": 1350,
        "health_signal": "healthy"
    });
    let gov_ok = run_ctl_json(&["silicon", "govern", "--input", "-"], Some(&gov_ok_in), 0);
    assert_eq!(gov_ok["assessment"], "satisfied");
    assert_eq!(gov_ok["health_status"], "healthy");
    assert_eq!(gov_ok["directive"]["target_fclk_mhz"], 1600);

    // Silicon governor ABFT fault -> +45 MHz floor ratchet and exit 3.
    let mut gov_fault_in = gov_ok_in.clone();
    gov_fault_in["health_signal"] = json!("abft_bit_flip");
    let gov_fault = run_ctl_json(
        &["silicon", "govern", "--input", "-"],
        Some(&gov_fault_in),
        3,
    );
    assert_eq!(gov_fault["assessment"], "variance:broken");
    assert_eq!(gov_fault["health_status"], "ratcheted");
    assert_eq!(gov_fault["directive"]["sm_clock_floor_mhz"], 945);
    assert_eq!(gov_fault["ratchet_steps"], 1);
}

#[test]
fn lease_clock_retry_budget_request_id_mesh_nix_dataplane_seam_and_machine_pipelines_work() {
    let boot_a = "11".repeat(32);
    let boot_b = "22".repeat(32);

    // lease-staleness: active -> exit 0, rebooted -> exit 3.
    let lease_active = json!({
        "lease": {
            "id": "lease-42",
            "owner": "worker-1",
            "generation": 3,
            "reserved_micro_usd": 50000,
            "expires": {
                "boot_id_hash": boot_a,
                "boottime_ns": 200000000000u64,
                "wall_epoch_secs": 1700000200u64
            }
        },
        "now": {
            "boot_id_hash": boot_a,
            "boottime_ns": 150000000000u64,
            "wall_epoch_secs": 1700000150u64
        }
    });
    let lease_ok = run_ctl_json(&["lease", "check", "--input", "-"], Some(&lease_active), 0);
    assert_eq!(lease_ok["stale"], false);
    assert_eq!(lease_ok["lease_id"], "lease-42");

    let mut lease_reboot = lease_active.clone();
    lease_reboot["now"]["boot_id_hash"] = json!(boot_b);
    let lease_stale = run_ctl_json(&["lease", "check", "--input", "-"], Some(&lease_reboot), 3);
    assert_eq!(lease_stale["stale"], true);
    assert_eq!(lease_stale["rebooted"], true);

    // clock-stamp: compare via stdin.
    let clock_in = json!({
        "earlier": {
            "boot_id_hash": boot_a,
            "boottime_ns": 10000000000u64,
            "wall_epoch_secs": 1700000000u64
        },
        "now": {
            "boot_id_hash": boot_a,
            "boottime_ns": 15000000000u64,
            "wall_epoch_secs": 1700000005u64
        },
        "deadline": {
            "boot_id_hash": boot_a,
            "boottime_ns": 20000000000u64,
            "wall_epoch_secs": 1700000010u64
        }
    });
    let clock_out = run_ctl_json(&["clock", "compare", "--input", "-"], Some(&clock_in), 0);
    assert_eq!(clock_out["rebooted"], false);
    assert_eq!(clock_out["elapsed_boottime_ns"], 5_000_000_000u64);
    assert_eq!(clock_out["deadline_expired"], false);

    // budget-admission: stateless stdin pipe.
    let budget_in = json!({
        "snapshot": {
            "fixed_overhead_uusd": 9000000,
            "month_spot_spent_uusd": 0,
            "month_reserved_uusd": 0,
            "today_spent_uusd": 0,
            "today_reserved_uusd": 0,
            "suspect_unreaped_count": 0,
            "active_lease_count": 0
        },
        "worst_case_uusd": 200000,
        "day_of_month": 15
    });
    let budget_ok = run_ctl_json(&["budget", "admit", "--input", "-"], Some(&budget_in), 0);
    assert_eq!(budget_ok["decision"], "admit");
    assert_eq!(budget_ok["worst_case_uusd"], 200_000);

    let mut budget_bad = budget_in.clone();
    budget_bad["snapshot"]["suspect_unreaped_count"] = json!(1);
    let budget_rej = run_ctl_json(&["budget", "admit", "--input", "-"], Some(&budget_bad), 3);
    assert_eq!(budget_rej["decision"], "reject");

    // retry-policy: retryable -> exit 0, exhausted -> exit 3.
    let retry_in = json!({
        "base_delay_ms": 100,
        "max_delay_ms": 500,
        "max_attempts": 3,
        "jitter_pct": 0,
        "attempt": 1,
        "seed_hex": "5a".repeat(32)
    });
    let retry_ok = run_ctl_json(&["retry", "decide", "--input", "-"], Some(&retry_in), 0);
    assert_eq!(retry_ok["can_retry"], true);
    assert_eq!(retry_ok["delay_ms"], 200);

    let mut retry_exhausted = retry_in.clone();
    retry_exhausted["attempt"] = json!(3);
    let retry_rej = run_ctl_json(
        &["retry", "decide", "--input", "-"],
        Some(&retry_exhausted),
        3,
    );
    assert_eq!(retry_rej["can_retry"], false);
    assert_eq!(retry_rej["delay_ms"], Value::Null);

    // request-id: derive via flag and via stdin.
    let zero_hex = "00".repeat(32);
    let req_flag = run_ctl_json(&["request-id", "derive", "--seed-hex", &zero_hex], None, 0);
    let uuid = req_flag["uuid_like"].as_str().expect("uuid_like");
    assert_eq!(uuid.len(), 36);
    assert_eq!(&uuid[14..15], "5");

    // mesh-ula: derive-ula via --node-id.
    let ula = run_ctl_json(
        &[
            "mesh",
            "derive-ula",
            "--node-id",
            "g15-01",
            "--site-id",
            "2",
        ],
        None,
        0,
    );
    assert_eq!(ula["node_id"], "g15-01");
    assert_eq!(ula["site_id"], 2);
    assert!(
        ula["ula_ipv6"]
            .as_str()
            .expect("ula_ipv6")
            .starts_with("fd4e:6f6d:6f73:2:")
    );

    // nix-store-path: parse-store-path valid -> exit 0, invalid -> exit 3.
    let valid_nix = "/nix/store/0123456789abcdfghijklmnpqrsvwxyz-nomos-cell";
    let nix_ok = run_ctl_json(&["nix", "parse-store-path", "--path", valid_nix], None, 0);
    assert_eq!(nix_ok["valid"], true);
    assert_eq!(nix_ok["hash"], "0123456789abcdfghijklmnpqrsvwxyz");
    assert_eq!(nix_ok["name"], "nomos-cell");
    assert_eq!(nix_ok["canonical_path"], valid_nix);

    let nix_bad = run_ctl_json(
        &["nix", "parse-store-path", "--path", "/tmp/not-a-store-path"],
        None,
        3,
    );
    assert_eq!(nix_bad["valid"], false);

    // inference-dataplane: assess-fs Ext4 -> exit 0, Btrfs -> exit 3.
    let dp_ok = run_ctl_json(
        &["dataplane", "assess-fs", "--input", "-"],
        Some(&json!({
            "fs_magic": 0xEF53u64,
            "has_nocow": false,
            "role": "direct_weight_stream"
        })),
        0,
    );
    assert_eq!(dp_ok["assessment"], "satisfied");

    let dp_bad = run_ctl_json(
        &["dataplane", "assess-fs", "--input", "-"],
        Some(&json!({
            "fs_magic": 0x9123_683Eu64,
            "has_nocow": false,
            "role": "direct_weight_stream"
        })),
        3,
    );
    assert_eq!(dp_bad["assessment"], "variance");

    // sovereign-service-seam: absent -> canonical Spindle -> Acumen -> HexCore -> Milieu plan (exit 0), /tmp -> boundary violation (exit 3).
    let seam_plan = run_ctl_json(
        &["seam", "plan", "--input", "-"],
        Some(&json!({
            "endpoints": [
                {
                    "role": "milieu",
                    "socket_path": "/run/milieu/gateway.sock",
                    "dev_ingress_addr": "127.0.0.1:7420",
                    "probe": "absent"
                },
                {
                    "role": "hexcore",
                    "socket_path": "/run/hexcore/daemon.sock",
                    "probe": "absent"
                },
                {
                    "role": "spindle",
                    "socket_path": "/run/nomos/spindle.sock",
                    "dev_ingress_addr": "127.0.0.1:9100",
                    "probe": "absent"
                },
                {
                    "role": "acumen",
                    "socket_path": "/run/nomos/acumen.sock",
                    "probe": "reachable"
                }
            ]
        })),
        0,
    );
    assert_eq!(seam_plan["ok"], true);
    assert_eq!(
        seam_plan["actions"],
        json!(["ProvisionSpindle", "WireHexCore", "WireMilieu"])
    );

    let seam_bad = run_ctl_json(
        &["seam", "plan", "--input", "-"],
        Some(&json!({
            "endpoints": [
                {
                    "role": "spindle",
                    "socket_path": "/tmp/spindle.sock",
                    "probe": "reachable"
                },
                {
                    "role": "acumen",
                    "socket_path": "/run/nomos/acumen.sock",
                    "probe": "reachable"
                }
            ]
        })),
        3,
    );
    assert_eq!(seam_bad["ok"], false);

    // machine-driver: step OffloadMachine via stdin.
    let machine_out = run_ctl_json(
        &["machine", "step", "--input", "-"],
        Some(&json!({
            "state": "init",
            "event": "budget_admitted",
            "now": {
                "boot_id_hash": 1,
                "boottime_ns": 100,
                "wall_epoch_secs": 1700000000
            }
        })),
        0,
    );
    assert_eq!(machine_out["state"], "Admitted");
    assert_eq!(machine_out["zone"], "us-central1-a");

    // --output <file> writes valid JSON to disk and leaves stdout/stderr empty.
    let out_dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("nomos-ctl-output-{}", std::process::id()));
    let _ = fs::remove_dir_all(&out_dir);
    fs::create_dir_all(&out_dir).expect("create output dir");
    let out_file = out_dir.join("ula.json");
    let out_str = out_file.to_str().expect("utf8 path");
    let out_cmd = run_ctl_raw(
        &[
            "mesh",
            "derive-ula",
            "--node-id",
            "blade-01",
            "--output",
            out_str,
        ],
        None,
    );
    assert_eq!(out_cmd.status.code(), Some(0));
    assert!(out_cmd.stdout.is_empty());
    assert!(out_cmd.stderr.is_empty());
    let written: Value =
        serde_json::from_slice(&fs::read(&out_file).expect("read output file")).expect("json");
    assert_eq!(written["node_id"], "blade-01");
    let _ = fs::remove_dir_all(&out_dir);

    // Usage / malformed JSON returns exit 2.
    let bad_json = run_ctl_raw(&["lease", "check", "--input", "-"], Some(b"{not-json"));
    assert_eq!(bad_json.status.code(), Some(2));
}

#[test]
fn silicon_preflight_maps_all_anvil_gpu_profiles_mma_shapes_and_rejects_tampered_sm86_allowed() {
    let mib: u64 = 1_048_576;

    // 1. Live Anvil lockout outputs for non-sm_86 cloud GPUs without host telemetry preserve N13 Indeterminate
    //    (exit 3, 0 stderr bytes, NOT exit 2 usage error) and never flag sm_86 throttling.
    for (gpu, mma_shape) in [
        ("H100 SXM", "M16N8K16F32"),
        ("A100 80GB SXM", "M16N8K16F16"),
        ("B200 SXM", "M16N8K32S32"),
    ] {
        let anvil_only = json!({
            "ok": true,
            "status": "allowed",
            "gpu": gpu,
            "mma_shape": mma_shape,
            "throughput_multiplier": 1
        });
        let indet = run_ctl_json(
            &["silicon", "preflight", "--input", "-"],
            Some(&anvil_only),
            3,
        );
        assert_eq!(indet["assessment"], "indeterminate");
        assert_eq!(indet["sm86_fp16_fp32_throttled"], false);
        assert_eq!(indet["recommended_precision"], "keep_requested");

        // Same Anvil GPU profile with complete host telemetry is admitted (exit 0).
        let with_host = json!({
            "ok": true,
            "status": "allowed",
            "gpu": gpu,
            "mma_shape": mma_shape,
            "bar1_bytes": 4096 * mib,
            "vram_bytes": 4096 * mib,
            "installed_physical_ram_bytes": 8192 * mib,
            "usable_os_ram_bytes": 7270 * mib,
            "max_tolerated_bios_reserved_bytes": 512 * mib,
            "amd_pstate_epp": "performance"
        });
        let admitted = run_ctl_json(
            &["silicon", "preflight", "--input", "-"],
            Some(&with_host),
            0,
        );
        assert_eq!(admitted["admitted_for_inference"], true);
        assert_eq!(admitted["assessment"], "satisfied");
        assert_eq!(admitted["sm86_fp16_fp32_throttled"], false);
    }

    // 2. Tampered sm_86 payload claiming status=allowed with FP16->FP32 mma_shape MUST be rejected (exit 3).
    let tampered_sm86 = json!({
        "ok": true,
        "status": "allowed",
        "gpu": "RTX 3050 Ti Laptop",
        "mma_shape": "M16N8K16F32",
        "bar1_bytes": 4096 * mib,
        "vram_bytes": 4096 * mib,
        "installed_physical_ram_bytes": 8192 * mib,
        "usable_os_ram_bytes": 7270 * mib,
        "max_tolerated_bios_reserved_bytes": 512 * mib,
        "amd_pstate_epp": "performance"
    });
    let tampered_out = run_ctl_json(
        &["silicon", "preflight", "--input", "-"],
        Some(&tampered_sm86),
        3,
    );
    assert_eq!(tampered_out["admitted_for_inference"], false);
    assert_eq!(tampered_out["sm86_fp16_fp32_throttled"], true);
    assert_eq!(
        tampered_out["recommended_precision"],
        "int8_accum_int32_or_fp16_accum_fp16"
    );

    // 3. Valid sm_86 allowed with unthrottled FP16->FP16 mma_shape is admitted (exit 0).
    let mut valid_sm86_f16 = tampered_sm86.clone();
    valid_sm86_f16["mma_shape"] = json!("M16N8K16F16");
    let valid_out = run_ctl_json(
        &["silicon", "preflight", "--input", "-"],
        Some(&valid_sm86_f16),
        0,
    );
    assert_eq!(valid_out["admitted_for_inference"], true);
    assert_eq!(valid_out["sm86_fp16_fp32_throttled"], false);

    // 4. Hyphenated precision field (`fp16-fp32` / `int8-int32` / `bf16-fp32`) works cleanly.
    let hyphen_rej = run_ctl_json(
        &["silicon", "preflight", "--input", "-"],
        Some(&json!({
            "gpu": "rtx3050ti",
            "precision": "fp16-fp32",
            "bar1_bytes": 4096 * mib,
            "vram_bytes": 4096 * mib,
            "installed_physical_ram_bytes": 8192 * mib,
            "usable_os_ram_bytes": 7270 * mib,
            "amd_pstate_epp": "performance"
        })),
        3,
    );
    assert_eq!(hyphen_rej["sm86_fp16_fp32_throttled"], true);

    let hyphen_ok = run_ctl_json(
        &["silicon", "preflight", "--input", "-"],
        Some(&json!({
            "gpu": "h100",
            "precision": "bf16-fp32",
            "bar1_bytes": 4096 * mib,
            "vram_bytes": 4096 * mib,
            "installed_physical_ram_bytes": 8192 * mib,
            "usable_os_ram_bytes": 7270 * mib,
            "amd_pstate_epp": "performance"
        })),
        0,
    );
    assert_eq!(hyphen_ok["admitted_for_inference"], true);

    // 5. Genuinely unknown GPU string still fails closed with usage exit 2.
    let unknown_gpu = run_ctl_raw(
        &["silicon", "preflight", "--input", "-"],
        Some(br#"{"gpu":"unknown-silicon-999","precision":"int8-int32"}"#),
    );
    assert_eq!(unknown_gpu.status.code(), Some(2));
}

#[test]
fn post_von_neumann_cold_slab_megakernel_and_edge_governor_cli_pipelines() {
    let mib: u64 = 1_048_576;

    // 1. `nomos-ctl halda admit-cold-slab --input - --format json`: admitted -> exit 0, 0 B stderr.
    let cold_ok_in = json!({
        "budget": {
            "t0_vram_budget_bytes": 4096 * mib,
            "t1_ram_budget_bytes": 7270 * mib,
            "t1_os_headroom_bytes": 1024 * mib,
            "t2_nvme_budget_bytes": 65536 * mib,
            "nvme_odirect_mib_per_s": 3359,
            "nvme_base_latency_us": 80,
            "layer0_1_gpu_compute_us": 800,
            "t1_max_hot_experts": 128,
            "t1_zram_isolated": true,
            "les_mtp_overlap_window_us": 1200
        },
        "workload": {
            "t0_trunk_and_attention_bytes": 2800 * mib,
            "t0_mtp_head_bytes": 384 * mib,
            "t0_hot_experts_bytes": 512 * mib,
            "t1_hot_expert_pool_bytes": 5120 * mib,
            "t1_hot_expert_count": 128,
            "zram_weight_spill_bytes": 0,
            "t2_sgntegrm_bytes": 16384 * mib,
            "t2_skill_engram_bytes": 2048 * mib,
            "t2_sgntmoe_cold_bytes": 12288 * mib,
            "engram_vram_bytes": 0,
            "engram_ram_bytes": 0,
            "engram_step0_read_bytes": 65536,
            "cold_expert_prefetch_bytes": 2 * mib
        }
    });
    let cold_ok = run_ctl_json(
        &[
            "halda",
            "admit-cold-slab",
            "--input",
            "-",
            "--format",
            "json",
        ],
        Some(&cold_ok_in),
        0,
    );
    assert_eq!(cold_ok["ok"], true);
    assert_eq!(cold_ok["zram_weight_spill_bytes"], 0);
    assert_eq!(cold_ok["t2_sgntegrm_bytes"], 16384 * mib);
    assert_eq!(cold_ok["t2_skill_engram_bytes"], 2048 * mib);
    assert_eq!(cold_ok["t2_sgntmoe_cold_bytes"], 12288 * mib);
    assert_eq!(cold_ok["cold_expert_prefetch_us"], 676);
    assert_eq!(cold_ok["les_mtp_prefetch_slack_us"], 524);

    // Reject > 128 hot experts, zram spill, and slow prefetch -> exit 3, 0 B stderr.
    let mut cold_hot_cap = cold_ok_in.clone();
    cold_hot_cap["workload"]["t1_hot_expert_count"] = json!(129);
    let rej_cap = run_ctl_json(
        &[
            "halda",
            "admit-cold-slab",
            "--input",
            "-",
            "--format",
            "json",
        ],
        Some(&cold_hot_cap),
        3,
    );
    assert_eq!(rej_cap["ok"], false);
    assert_eq!(rej_cap["error_code"], "tier1_hot_expert_cap_exceeded");

    let mut cold_zram = cold_ok_in.clone();
    cold_zram["budget"]["t1_zram_isolated"] = json!(false);
    let rej_zram = run_ctl_json(
        &["halda", "admit-cold-slab", "--input", "-"],
        Some(&cold_zram),
        3,
    );
    assert_eq!(rej_zram["ok"], false);
    assert_eq!(rej_zram["error_code"], "zram_isolation_violated");

    let mut cold_slow = cold_ok_in.clone();
    cold_slow["budget"]["les_mtp_overlap_window_us"] = json!(676);
    let rej_slow = run_ctl_json(
        &["halda", "admit-cold-slab", "--input", "-"],
        Some(&cold_slow),
        3,
    );
    assert_eq!(rej_slow["ok"], false);
    assert_eq!(rej_slow["error_code"], "les_mtp_prefetch_exceeds_window");

    // Bad flag and malformed JSON on cold-slab -> exit 2 (with EPIPE-tolerant stdin).
    let bad_flag_cold = run_ctl_raw(
        &["halda", "admit-cold-slab", "--bogus-flag", "1"],
        Some(br#"{"ignored":true}"#),
    );
    assert_eq!(bad_flag_cold.status.code(), Some(2));
    let bad_json_cold = run_ctl_raw(
        &["halda", "admit-cold-slab", "--input", "-"],
        Some(b"{not-json"),
    );
    assert_eq!(bad_json_cold.status.code(), Some(2));

    // 2. `nomos-ctl silicon guard-megakernel --input - --format json`: admitted -> exit 0, 0 B stderr.
    let mega_ok_in = json!({
        "gpu_class": "sm_86",
        "sm_count": 20,
        "max_active_blocks_per_sm": 16,
        "requested_blocks": 320,
        "doorbell_mode": "asymmetric_doorbell_only"
    });
    let mega_ok = run_ctl_json(
        &[
            "silicon",
            "guard-megakernel",
            "--input",
            "-",
            "--format",
            "json",
        ],
        Some(&mega_ok_in),
        0,
    );
    assert_eq!(mega_ok["admitted"], true);
    assert_eq!(mega_ok["assessment"], "satisfied");
    assert_eq!(mega_ok["max_concurrent_blocks"], 320);
    assert_eq!(mega_ok["occupancy_headroom_blocks"], 0);
    assert_eq!(mega_ok["occupancy_safe"], true);
    assert_eq!(mega_ok["doorbell_safe"], true);
    assert_eq!(mega_ok["reject_reason"], Value::Null);

    // Deadlock (> 320 blocks) -> exit 3, 0 B stderr.
    let mut mega_deadlock_in = mega_ok_in.clone();
    mega_deadlock_in["requested_blocks"] = json!(321);
    let mega_deadlock = run_ctl_json(
        &[
            "silicon",
            "guard-megakernel",
            "--input",
            "-",
            "--format",
            "json",
        ],
        Some(&mega_deadlock_in),
        3,
    );
    assert_eq!(mega_deadlock["admitted"], false);
    assert_eq!(mega_deadlock["assessment"], "variance:broken");
    assert_eq!(mega_deadlock["occupancy_safe"], false);
    assert_eq!(mega_deadlock["reject_reason"], "occupancy_deadlock_risk");

    // PCIe GPU spin-polling -> exit 3, 0 B stderr.
    let mut mega_spin_in = mega_ok_in.clone();
    mega_spin_in["doorbell_mode"] = json!("pcie_gpu_spin_poll");
    let mega_spin = run_ctl_json(
        &["silicon", "guard-megakernel", "--input", "-"],
        Some(&mega_spin_in),
        3,
    );
    assert_eq!(mega_spin["admitted"], false);
    assert_eq!(mega_spin["doorbell_safe"], false);
    assert_eq!(mega_spin["reject_reason"], "pcie_spin_poll_forbidden");

    // Zero geometry -> Indeterminate -> exit 3, 0 B stderr.
    let mut mega_zero_in = mega_ok_in.clone();
    mega_zero_in["sm_count"] = json!(0);
    let mega_zero = run_ctl_json(
        &["silicon", "guard-megakernel", "--input", "-"],
        Some(&mega_zero_in),
        3,
    );
    assert_eq!(mega_zero["admitted"], false);
    assert_eq!(mega_zero["assessment"], "indeterminate");
    assert_eq!(mega_zero["reject_reason"], "invalid_launch_geometry");

    // Invalid doorbell_mode and unknown flag -> exit 2.
    let bad_doorbell = run_ctl_raw(
        &["silicon", "guard-megakernel", "--input", "-"],
        Some(br#"{"gpu_class":"sm_86","sm_count":20,"max_active_blocks_per_sm":16,"requested_blocks":320,"doorbell_mode":"bogus"}"#),
    );
    assert_eq!(bad_doorbell.status.code(), Some(2));
    let bad_flag_mega = run_ctl_raw(
        &["silicon", "guard-megakernel", "--unknown"],
        Some(br#"{"ignored":true}"#),
    );
    assert_eq!(bad_flag_mega.status.code(), Some(2));

    // 3. `nomos-ctl silicon govern-edge --input - --format json`: admitted decode & prefill -> exit 0.
    let edge_ok_in = json!({
        "requested_phase": "decode_knee",
        "smu_pm_table_version": 0x0040_0005u32,
        "smu_clocks": {
            "fclk_mhz": 1600,
            "uclk_mhz": 1600,
            "mclk_mhz": 1600,
            "socclk_mhz": 1200
        },
        "observed_sm_clock_mhz": 1350,
        "health_signal": "healthy",
        "amd_pstate_epp": "performance",
        "poller_scheduling": {
            "policy": "sched_fifo",
            "priority": 60
        }
    });
    let edge_ok = run_ctl_json(
        &["silicon", "govern-edge", "--input", "-", "--format", "json"],
        Some(&edge_ok_in),
        0,
    );
    assert_eq!(edge_ok["admitted"], true);
    assert_eq!(edge_ok["assessment"], "satisfied");
    assert_eq!(edge_ok["amd_pstate_epp_performance"], true);
    assert_eq!(edge_ok["fclk_locked"], true);
    assert_eq!(edge_ok["poller_sched_fifo_admitted"], true);
    assert_eq!(edge_ok["directive"]["target_sm_clock_mhz"], 1350);
    assert_eq!(edge_ok["directive"]["target_fclk_mhz"], 1600);

    let mut edge_prefill_in = edge_ok_in.clone();
    edge_prefill_in["requested_phase"] = json!("prefill");
    edge_prefill_in["observed_sm_clock_mhz"] = json!(1695);
    let edge_prefill = run_ctl_json(
        &["silicon", "govern-edge", "--input", "-"],
        Some(&edge_prefill_in),
        0,
    );
    assert_eq!(edge_prefill["admitted"], true);
    assert_eq!(edge_prefill["directive"]["target_sm_clock_mhz"], 1695);

    // Reject SCHED_OTHER poller -> exit 3, 0 B stderr.
    let mut edge_other_in = edge_ok_in.clone();
    edge_other_in["poller_scheduling"] = json!({"policy": "sched_other"});
    let edge_other = run_ctl_json(
        &["silicon", "govern-edge", "--input", "-"],
        Some(&edge_other_in),
        3,
    );
    assert_eq!(edge_other["admitted"], false);
    assert_eq!(edge_other["poller_sched_fifo_admitted"], false);
    assert_eq!(edge_other["assessment"], "variance");

    // Missing EPP -> Indeterminate -> exit 3, 0 B stderr.
    let mut edge_missing_epp = edge_ok_in.clone();
    edge_missing_epp["amd_pstate_epp"] = Value::Null;
    let edge_indet = run_ctl_json(
        &["silicon", "govern-edge", "--input", "-"],
        Some(&edge_missing_epp),
        3,
    );
    assert_eq!(edge_indet["admitted"], false);
    assert_eq!(edge_indet["assessment"], "indeterminate");

    // ABFT fault -> +45 MHz floor ratchet (1350 -> 1395) -> exit 3, 0 B stderr.
    let mut edge_fault_in = edge_ok_in.clone();
    edge_fault_in["health_signal"] = json!("abft_bit_flip");
    let edge_fault = run_ctl_json(
        &["silicon", "govern-edge", "--input", "-"],
        Some(&edge_fault_in),
        3,
    );
    assert_eq!(edge_fault["admitted"], false);
    assert_eq!(edge_fault["assessment"], "variance:broken");
    assert_eq!(edge_fault["directive"]["sm_clock_floor_mhz"], 1395);

    // Bad policy string -> exit 2.
    let bad_policy = run_ctl_raw(
        &["silicon", "govern-edge", "--input", "-"],
        Some(br#"{"requested_phase":"decode_knee","poller_scheduling":{"policy":"sched_bogus"}}"#),
    );
    assert_eq!(bad_policy.status.code(), Some(2));

    // Strict fail-closed JSON validation on all three ADR 0041 subcommands (exit 2):
    // unknown keys, wrong-typed optional fields, u32 overflow, and non-object roots.
    let mut cold_bad_opt = cold_ok_in.clone();
    cold_bad_opt["workload"]["zram_weight_spill_bytes"] = json!("not-a-number");
    assert_eq!(
        run_ctl_raw(
            &["halda", "admit-cold-slab", "--input", "-"],
            Some(cold_bad_opt.to_string().as_bytes()),
        )
        .status
        .code(),
        Some(2)
    );
    let mut cold_u32_overflow = cold_ok_in.clone();
    cold_u32_overflow["budget"]["t1_max_hot_experts"] = json!(5_000_000_000u64);
    assert_eq!(
        run_ctl_raw(
            &["halda", "admit-cold-slab", "--input", "-"],
            Some(cold_u32_overflow.to_string().as_bytes()),
        )
        .status
        .code(),
        Some(2)
    );
    let mut cold_unknown_key = cold_ok_in.clone();
    cold_unknown_key["unexpected_field"] = json!(1);
    assert_eq!(
        run_ctl_raw(
            &["halda", "admit-cold-slab", "--input", "-"],
            Some(cold_unknown_key.to_string().as_bytes()),
        )
        .status
        .code(),
        Some(2)
    );
    let mut mega_unknown_key = mega_ok_in.clone();
    mega_unknown_key["evil"] = json!(true);
    assert_eq!(
        run_ctl_raw(
            &["silicon", "guard-megakernel", "--input", "-"],
            Some(mega_unknown_key.to_string().as_bytes()),
        )
        .status
        .code(),
        Some(2)
    );
    let mut edge_bad_epp_type = edge_ok_in.clone();
    edge_bad_epp_type["amd_pstate_epp"] = json!(12345);
    assert_eq!(
        run_ctl_raw(
            &["silicon", "govern-edge", "--input", "-"],
            Some(edge_bad_epp_type.to_string().as_bytes()),
        )
        .status
        .code(),
        Some(2)
    );
    let mut edge_bad_poller_type = edge_ok_in.clone();
    edge_bad_poller_type["poller_scheduling"] = json!("sched_fifo");
    assert_eq!(
        run_ctl_raw(
            &["silicon", "govern-edge", "--input", "-"],
            Some(edge_bad_poller_type.to_string().as_bytes()),
        )
        .status
        .code(),
        Some(2)
    );
    let mut edge_bad_smu_type = edge_ok_in.clone();
    edge_bad_smu_type["smu_clocks"] = json!("bad");
    assert_eq!(
        run_ctl_raw(
            &["silicon", "govern-edge", "--input", "-"],
            Some(edge_bad_smu_type.to_string().as_bytes()),
        )
        .status
        .code(),
        Some(2)
    );
    let mut edge_unknown_key = edge_ok_in.clone();
    edge_unknown_key["unknown_field"] = json!(true);
    assert_eq!(
        run_ctl_raw(
            &["silicon", "govern-edge", "--input", "-"],
            Some(edge_unknown_key.to_string().as_bytes()),
        )
        .status
        .code(),
        Some(2)
    );
    assert_eq!(
        run_ctl_raw(
            &["silicon", "guard-megakernel", "--input", "-"],
            Some(b"[]")
        )
        .status
        .code(),
        Some(2)
    );

    // BLOCKER-1: Duplicate JSON keys at root, nested object, and inside arrays -> exit 2.
    assert_eq!(
        run_ctl_raw(
            &["silicon", "guard-megakernel", "--input", "-", "--format", "json"],
            Some(
                br#"{"gpu_class":"sm_86","sm_count":"WRONG_TYPE","sm_count":20,"max_active_blocks_per_sm":16,"requested_blocks":999999,"requested_blocks":160,"doorbell_mode":"pcie_gpu_spin_poll","doorbell_mode":"asymmetric_doorbell_only"}"#,
            ),
        )
        .status
        .code(),
        Some(2)
    );
    let cold_dup_nested = format!(
        r#"{{"budget":{{"t0_vram_budget_bytes":{},"t1_ram_budget_bytes":{},"t1_os_headroom_bytes":{},"t2_nvme_budget_bytes":{},"nvme_odirect_mib_per_s":3359,"nvme_base_latency_us":80,"layer0_1_gpu_compute_us":800,"t1_max_hot_experts":128,"t1_zram_isolated":"EVIL","t1_zram_isolated":true,"les_mtp_overlap_window_us":1200}},"workload":{{"t0_trunk_and_attention_bytes":{},"t1_hot_expert_pool_bytes":{},"t1_hot_expert_count":9999,"t1_hot_expert_count":128,"t2_sgntegrm_bytes":{},"t2_sgntmoe_cold_bytes":{},"engram_step0_read_bytes":65536,"cold_expert_prefetch_bytes":{}}}}}"#,
        4096 * mib,
        7270 * mib,
        1024 * mib,
        65536 * mib,
        2800 * mib,
        5120 * mib,
        16384 * mib,
        12288 * mib,
        2 * mib,
    );
    assert_eq!(
        run_ctl_raw(
            &[
                "halda",
                "admit-cold-slab",
                "--input",
                "-",
                "--format",
                "json"
            ],
            Some(cold_dup_nested.as_bytes()),
        )
        .status
        .code(),
        Some(2)
    );
    assert_eq!(
        run_ctl_raw(
            &["seam", "plan", "--input", "-"],
            Some(
                br#"{"endpoints":[{"role":"spindle","socket_path":"/tmp/bad","socket_path":"/run/nomos/spindle.sock","probe":"reachable"}]}"#,
            ),
        )
        .status
        .code(),
        Some(2)
    );

    // BLOCKER-2: Simultaneous conflicting or wrong-typed GPU alias keys -> exit 2.
    assert_eq!(
        run_ctl_raw(
            &["silicon", "guard-megakernel", "--input", "-", "--format", "json"],
            Some(
                br#"{"gpu_class":"h100","gpu_arch":"sm_86","gpu":12345,"sm_count":20,"max_active_blocks_per_sm":32,"requested_blocks":640,"doorbell_mode":"asymmetric_doorbell_only"}"#,
            ),
        )
        .status
        .code(),
        Some(2)
    );
    assert_eq!(
        run_ctl_raw(
            &["silicon", "guard-megakernel", "--input", "-", "--format", "json"],
            Some(
                br#"{"gpu_class":"h100","gpu_arch":"h100","sm_count":20,"max_active_blocks_per_sm":32,"requested_blocks":640,"doorbell_mode":"asymmetric_doorbell_only"}"#,
            ),
        )
        .status
        .code(),
        Some(2)
    );

    // BLOCKER-3: Duplicate single-valued CLI flags and mutually exclusive --input + direct flag -> exit 2.
    let mega_payload = mega_ok_in.to_string();
    assert_eq!(
        run_ctl_raw(
            &[
                "silicon",
                "guard-megakernel",
                "--input",
                "/nonexistent/should/fail",
                "--input",
                "-",
                "--format",
                "text",
                "--format",
                "json",
            ],
            Some(mega_payload.as_bytes()),
        )
        .status
        .code(),
        Some(2)
    );
    assert_eq!(
        run_ctl_raw(
            &[
                "silicon",
                "guard-megakernel",
                "--input",
                "-",
                "--format",
                "text",
                "--format",
                "json",
            ],
            Some(mega_payload.as_bytes()),
        )
        .status
        .code(),
        Some(2)
    );
    assert_eq!(
        run_ctl_raw(
            &[
                "request-id",
                "derive",
                "--seed-hex",
                &"00".repeat(32),
                "--input",
                "/nonexistent/file.json",
            ],
            None,
        )
        .status
        .code(),
        Some(2)
    );
    assert_eq!(
        run_ctl_raw(
            &[
                "nix",
                "parse-store-path",
                "--path",
                "/nix/store/0123456789abcdfghijklmnpqrsvwxyz-nomos-cell",
                "--input",
                "/nonexistent/file.json",
            ],
            None,
        )
        .status
        .code(),
        Some(2)
    );
    assert_eq!(
        run_ctl_raw(
            &[
                "mesh",
                "derive-ula",
                "--node-id",
                "g15-01",
                "--input",
                "/nonexistent/file.json",
            ],
            None,
        )
        .status
        .code(),
        Some(2)
    );
    assert_eq!(
        run_ctl_raw(&["budget", "--db", "/tmp/a.db", "--db", "/tmp/b.db"], None,)
            .status
            .code(),
        Some(2)
    );
    assert_eq!(
        run_ctl_raw(
            &["mesh", "derive-ula", "--node-id", "a", "--node-id", "b",],
            None,
        )
        .status
        .code(),
        Some(2)
    );
}

#[test]
fn adr0042_many_body_interference_and_three_pipe_cli_pipelines_enforce_invariants() {
    let mib: u64 = 1_024 * 1_024;

    // 1. `nomos-ctl silicon guard-interference --input - --format json`: admitted 4-pillar Zen 3.
    let guard_ok_in = json!({
        "dram_channels": 1,
        "cpu_microarch": "amd_zen3",
        "lsf_stream_op": "vmovntdqa",
        "lsf_enabled": true,
        "rcl_enabled": true,
        "cows_enabled": true,
        "cows_kernel": "fp32_bushy_tree_wy",
        "cows_max_tree_depth": 4,
        "lar_enabled": true
    });
    let guard_ok = run_ctl_json(
        &[
            "silicon",
            "guard-interference",
            "--input",
            "-",
            "--format",
            "json",
        ],
        Some(&guard_ok_in),
        0,
    );
    assert_eq!(guard_ok["admitted"], true);
    assert_eq!(guard_ok["assessment"], "satisfied");
    assert_eq!(guard_ok["lsf_valid"], true);
    assert_eq!(guard_ok["cows_valid"], true);
    assert_eq!(guard_ok["single_channel_lar_rcl_active"], true);
    assert_eq!(guard_ok["reject_reason"], Value::Null);

    // Intel Core + PrefetchNta admitted -> exit 0.
    let mut intel_in = guard_ok_in.clone();
    intel_in["cpu_microarch"] = json!("intel_core");
    intel_in["lsf_stream_op"] = json!("prefetch_nta");
    let intel_ok = run_ctl_json(
        &["silicon", "guard-interference", "--input", "-"],
        Some(&intel_in),
        0,
    );
    assert_eq!(intel_ok["admitted"], true);
    assert_eq!(intel_ok["assessment"], "satisfied");

    // Zen 3 + PrefetchNta -> Variance::ValueDiffers -> exit 3, 0 B stderr.
    let mut bad_lsf_in = guard_ok_in.clone();
    bad_lsf_in["lsf_stream_op"] = json!("prefetch_nta");
    let bad_lsf = run_ctl_json(
        &["silicon", "guard-interference", "--input", "-"],
        Some(&bad_lsf_in),
        3,
    );
    assert_eq!(bad_lsf["admitted"], false);
    assert_eq!(bad_lsf["assessment"], "variance");
    assert_eq!(bad_lsf["lsf_valid"], false);
    assert_eq!(bad_lsf["reject_reason"], "incompatible_lsf_stream_op");

    // Single-channel LAR + RCL without LSF -> Variance::Broken -> exit 3, 0 B stderr.
    let mut collapse_in = guard_ok_in.clone();
    collapse_in["lsf_enabled"] = json!(false);
    collapse_in["lsf_stream_op"] = Value::Null;
    let collapse = run_ctl_json(
        &["silicon", "guard-interference", "--input", "-"],
        Some(&collapse_in),
        3,
    );
    assert_eq!(collapse["admitted"], false);
    assert_eq!(collapse["assessment"], "variance:broken");
    assert_eq!(
        collapse["reject_reason"],
        "single_channel_many_body_collapse"
    );

    // COWS tree depth > 4 -> Variance::ValueDiffers -> exit 3, 0 B stderr.
    let mut bad_cows_in = guard_ok_in.clone();
    bad_cows_in["cows_max_tree_depth"] = json!(5);
    let bad_cows = run_ctl_json(
        &["silicon", "guard-interference", "--input", "-"],
        Some(&bad_cows_in),
        3,
    );
    assert_eq!(bad_cows["admitted"], false);
    assert_eq!(bad_cows["assessment"], "variance");
    assert_eq!(bad_cows["reject_reason"], "invalid_cows_tree_config");

    // Missing telemetry (dram_channels = null) -> Indeterminate -> exit 3, 0 B stderr.
    let mut missing_in = guard_ok_in.clone();
    missing_in["dram_channels"] = Value::Null;
    let missing = run_ctl_json(
        &["silicon", "guard-interference", "--input", "-"],
        Some(&missing_in),
        3,
    );
    assert_eq!(missing["admitted"], false);
    assert_eq!(missing["assessment"], "indeterminate");
    assert_eq!(missing["reject_reason"], "missing_or_invalid_telemetry");

    // Strict fail-closed JSON/CLI validation on guard-interference -> exit 2.
    let mut guard_unknown = guard_ok_in.clone();
    guard_unknown["extra"] = json!(true);
    for bad_payload in [
        guard_unknown.to_string(),
        r#"{"dram_channels":"one","lsf_enabled":true,"rcl_enabled":true,"cows_enabled":true,"lar_enabled":true}"#.to_owned(),
        r#"{"dram_channels":1,"cpu_microarch":"arm64","lsf_enabled":false,"rcl_enabled":false,"cows_enabled":false,"lar_enabled":false}"#.to_owned(),
        r#"{"dram_channels":1,"dram_channels":2,"lsf_enabled":false,"rcl_enabled":false,"cows_enabled":false,"lar_enabled":false}"#.to_owned(),
        "[]".to_owned(),
    ] {
        assert_eq!(
            run_ctl_raw(
                &["silicon", "guard-interference", "--input", "-"],
                Some(bad_payload.as_bytes()),
            )
            .status
            .code(),
            Some(2)
        );
    }
    assert_eq!(
        run_ctl_raw(
            &[
                "silicon",
                "guard-interference",
                "--input",
                "-",
                "--input",
                "-"
            ],
            Some(guard_ok_in.to_string().as_bytes()),
        )
        .status
        .code(),
        Some(2)
    );

    // 2. `nomos-ctl dataplane admit-three-pipe --input - --format json`: admitted 48/96/112 plan.
    let pipe_ok_in = json!({
        "budget": {
            "t0_vram_budget_bytes": 4_096 * mib,
            "t0_min_vram_headroom_bytes": 256 * mib,
            "t1_ram_budget_bytes": 7_270 * mib,
            "t1_os_headroom_bytes": 1_024 * mib,
            "t2_nvme_budget_bytes": 64 * 1_024 * mib
        },
        "placement": {
            "num_moe_layers": 40,
            "total_experts_per_layer": 256,
            "t0_vram_experts": 48,
            "t1_ram_experts": 96,
            "t2_nvme_experts": 112,
            "t0_trunk_bytes": 1_500 * mib,
            "t0_mtp_bytes": 256 * mib,
            "t0_state_bytes": 128 * mib,
            "t0_kv_bytes": 256 * mib,
            "t0_expert_bytes": 768 * 1_024,
            "t1_expert_bytes": mib,
            "t2_nvme_slab_bytes_per_expert": mib,
            "t2_nvme_slab_offset_bytes": 4_096
        }
    });
    let pipe_ok = run_ctl_json(
        &[
            "dataplane",
            "admit-three-pipe",
            "--input",
            "-",
            "--format",
            "json",
        ],
        Some(&pipe_ok_in),
        0,
    );
    assert_eq!(pipe_ok["ok"], true);
    assert_eq!(pipe_ok["total_experts_per_layer"], 256);
    assert_eq!(pipe_ok["total_experts"], 10_240);
    assert_eq!(pipe_ok["t0_vram_used_bytes"], 3_580 * mib);
    assert_eq!(pipe_ok["t0_vram_free_bytes"], 516 * mib);
    assert_eq!(pipe_ok["t1_ram_used_bytes"], 3_840 * mib);
    assert_eq!(pipe_ok["t2_nvme_used_bytes"], 4_480 * mib);

    // Partition mismatch -> exit 3, 0 B stderr.
    let mut pipe_mismatch_in = pipe_ok_in.clone();
    pipe_mismatch_in["placement"]["t2_nvme_experts"] = json!(111);
    let pipe_mismatch = run_ctl_json(
        &["dataplane", "admit-three-pipe", "--input", "-"],
        Some(&pipe_mismatch_in),
        3,
    );
    assert_eq!(pipe_mismatch["ok"], false);
    assert_eq!(pipe_mismatch["error_code"], "expert_partition_mismatch");

    // Tier 0 VRAM headroom < 256 MiB -> exit 3, 0 B stderr.
    let mut pipe_t0_in = pipe_ok_in.clone();
    pipe_t0_in["placement"]["t0_kv_bytes"] = json!(516 * mib + 1);
    let pipe_t0 = run_ctl_json(
        &["dataplane", "admit-three-pipe", "--input", "-"],
        Some(&pipe_t0_in),
        3,
    );
    assert_eq!(pipe_t0["ok"], false);
    assert_eq!(pipe_t0["error_code"], "tier0_vram_headroom_insufficient");

    // Unaligned Tier 2 NVMe slab -> exit 3, 0 B stderr.
    let mut pipe_unaligned_in = pipe_ok_in.clone();
    pipe_unaligned_in["placement"]["t2_nvme_slab_bytes_per_expert"] = json!(4_097);
    let pipe_unaligned = run_ctl_json(
        &["dataplane", "admit-three-pipe", "--input", "-"],
        Some(&pipe_unaligned_in),
        3,
    );
    assert_eq!(pipe_unaligned["ok"], false);
    assert_eq!(pipe_unaligned["error_code"], "unaligned_tier2_nvme_slab");

    // Strict fail-closed JSON/CLI validation on admit-three-pipe -> exit 2.
    let mut pipe_unknown_root = pipe_ok_in.clone();
    pipe_unknown_root["evil"] = json!(1);
    let mut pipe_unknown_budget = pipe_ok_in.clone();
    pipe_unknown_budget["budget"]["extra"] = json!(1);
    let mut pipe_bad_type = pipe_ok_in.clone();
    pipe_bad_type["placement"]["t0_vram_experts"] = json!("48");
    for bad_payload in [
        pipe_unknown_root.to_string(),
        pipe_unknown_budget.to_string(),
        pipe_bad_type.to_string(),
        "[]".to_owned(),
    ] {
        assert_eq!(
            run_ctl_raw(
                &["dataplane", "admit-three-pipe", "--input", "-"],
                Some(bad_payload.as_bytes()),
            )
            .status
            .code(),
            Some(2)
        );
    }
    assert_eq!(
        run_ctl_raw(
            &[
                "dataplane",
                "admit-three-pipe",
                "--input",
                "-",
                "--format",
                "json",
                "--format",
                "text"
            ],
            Some(pipe_ok_in.to_string().as_bytes()),
        )
        .status
        .code(),
        Some(2)
    );
}

#[test]
fn carbon_audit_regression_dangling_flags_canonical_uints_neg_zero_and_strict_composable_json() {
    let mib: u64 = 1_048_576;
    let boot_a = "11".repeat(32);
    let zero_hex = "00".repeat(32);
    let guard_ok = json!({
        "dram_channels": 1,
        "cpu_microarch": "amd_zen3",
        "lsf_stream_op": "vmovntdqa",
        "lsf_enabled": true,
        "rcl_enabled": true,
        "cows_enabled": true,
        "cows_kernel": "fp32_bushy_tree_wy",
        "cows_max_tree_depth": 4,
        "lar_enabled": true
    })
    .to_string();

    // 1. Dangling `--` and `--flag` value swallowing in take_flag_value -> exit 2 (never exit 0/1 or create `./--`).
    for args in [
        &["silicon", "guard-interference", "--input", "--"][..],
        &["silicon", "guard-interference", "--input", "--unknown-flag"][..],
        &[
            "silicon",
            "guard-interference",
            "--input",
            "-",
            "--output",
            "--",
        ][..],
        &["dataplane", "admit-three-pipe", "--input", "--"][..],
        &["capabilities", "--input", "-", "--format", "json"][..],
    ] {
        let out = run_ctl_raw(args, Some(guard_ok.as_bytes()));
        assert_eq!(
            out.status.code(),
            Some(2),
            "expected exit 2 for dangling/flag value args {args:?}, got {:?}",
            out.status.code()
        );
    }

    // 2. Canonical CLI unsigned integers reject leading `+` and leading zeros (`00`, `005`, `010`), while accepting `0`.
    let site_zero = run_ctl_json(
        &[
            "mesh",
            "derive-ula",
            "--node-id",
            "g15-01",
            "--site-id",
            "0",
        ],
        None,
        0,
    );
    assert_eq!(site_zero["site_id"], 0);

    for bad_uint_args in [
        &[
            "mesh",
            "derive-ula",
            "--node-id",
            "g15-01",
            "--site-id",
            "+5",
        ][..],
        &[
            "mesh",
            "derive-ula",
            "--node-id",
            "g15-01",
            "--site-id",
            "005",
        ][..],
        &[
            "mesh",
            "derive-ula",
            "--node-id",
            "g15-01",
            "--site-id",
            "00",
        ][..],
        &[
            "burst",
            "plan",
            "--profile",
            "c3d-standard-16-lssd",
            "--mins",
            "+10",
            "--job-id",
            "j1",
            "--db",
            "/nonexistent/db.sqlite",
        ][..],
        &[
            "burst",
            "plan",
            "--profile",
            "c3d-standard-16-lssd",
            "--mins",
            "010",
            "--job-id",
            "j1",
            "--db",
            "/nonexistent/db.sqlite",
        ][..],
    ] {
        assert_eq!(
            run_ctl_raw(bad_uint_args, None).status.code(),
            Some(2),
            "expected exit 2 for non-canonical uint args {bad_uint_args:?}"
        );
    }

    // 3. `mesh derive-ula`: reject `--input` combined with `--site-id`/`--pubkey-hex` (override smuggling),
    //    and reject unknown keys, `null`, wrong types, and `-0` in JSON input -> exit 2.
    let ula_json_ok = run_ctl_json(
        &["mesh", "derive-ula", "--input", "-", "--format", "json"],
        Some(&json!({"node_id": "g15-01", "site_id": 2})),
        0,
    );
    assert_eq!(ula_json_ok["node_id"], "g15-01");
    assert_eq!(ula_json_ok["site_id"], 2);

    assert_eq!(
        run_ctl_raw(
            &[
                "mesh",
                "derive-ula",
                "--input",
                "-",
                "--site-id",
                "99",
                "--format",
                "json",
            ],
            Some(br#"{"node_id":"g15-01","site_id":"evil_not_u16","smuggled_key":123}"#),
        )
        .status
        .code(),
        Some(2)
    );
    assert_eq!(
        run_ctl_raw(
            &[
                "mesh",
                "derive-ula",
                "--input",
                "-",
                "--pubkey-hex",
                &zero_hex,
            ],
            Some(br#"{"node_id":"g15-01"}"#),
        )
        .status
        .code(),
        Some(2)
    );
    for bad_ula_json in [
        r#"{"node_id":"g15-01","site_id":-0,"pubkey_hex":null,"unknown":1}"#,
        r#"{"node_id":"g15-01","site_id":-0}"#,
        r#"{"node_id":"g15-01","site_id":"bad"}"#,
        r#"{"node_id":"g15-01","pubkey_hex":null}"#,
        r#"{"node_id":"g15-01","unknown":1}"#,
        "[]",
    ] {
        assert_eq!(
            run_ctl_raw(
                &["mesh", "derive-ula", "--input", "-", "--format", "json"],
                Some(bad_ula_json.as_bytes()),
            )
            .status
            .code(),
            Some(2),
            "expected exit 2 for bad mesh derive-ula JSON {bad_ula_json}"
        );
    }

    // 4. Negative-zero JSON (`-0`, `-0.0`, `-1e-400`) rejected globally across JSON inputs -> exit 2.
    for neg_zero_payload in [
        r#"{"dram_channels":-0,"cpu_microarch":"amd_zen3","lsf_stream_op":"vmovntdqa","lsf_enabled":true,"rcl_enabled":true,"cows_enabled":true,"cows_kernel":"fp32_bushy_tree_wy","cows_max_tree_depth":4,"lar_enabled":true}"#,
        r#"{"dram_channels":1,"cpu_microarch":"amd_zen3","lsf_stream_op":"vmovntdqa","lsf_enabled":true,"rcl_enabled":true,"cows_enabled":true,"cows_kernel":"fp32_bushy_tree_wy","cows_max_tree_depth":-0.0,"lar_enabled":true}"#,
        r#"{"dram_channels":1,"cpu_microarch":"amd_zen3","lsf_stream_op":"vmovntdqa","lsf_enabled":true,"rcl_enabled":true,"cows_enabled":true,"cows_kernel":"fp32_bushy_tree_wy","cows_max_tree_depth":-1e-400,"lar_enabled":true}"#,
    ] {
        assert_eq!(
            run_ctl_raw(
                &["silicon", "guard-interference", "--input", "-"],
                Some(neg_zero_payload.as_bytes()),
            )
            .status
            .code(),
            Some(2)
        );
    }

    // 5. Strict unknown-key and wrong-type/`null` rejection on all earlier composable `--input` commands -> exit 2.
    let cases: &[(&[&str], Value)] = &[
        (
            &["request-id", "derive", "--input", "-"],
            json!({"seed_hex": zero_hex, "unknown": 1}),
        ),
        (
            &["nix", "parse-store-path", "--input", "-"],
            json!({"path": "/nix/store/0123456789abcdfghijklmnpqrsvwxyz-nomos-cell", "unknown": 1}),
        ),
        (
            &["machine", "step", "--input", "-"],
            json!({
                "state": "init",
                "event": "budget_admitted",
                "now": {"boot_id_hash": 1, "boottime_ns": 100, "wall_epoch_secs": 1700000000},
                "unknown": 1
            }),
        ),
        (
            &["machine", "step", "--input", "-"],
            json!({
                "state": "init",
                "event": "budget_admitted",
                "retries": "bad",
                "now": {"boot_id_hash": 1, "boottime_ns": 100, "wall_epoch_secs": 1700000000}
            }),
        ),
        (
            &["clock", "compare", "--input", "-"],
            json!({
                "earlier": {"boot_id_hash": boot_a, "boottime_ns": 10, "wall_epoch_secs": 10},
                "now": {"boot_id_hash": boot_a, "boottime_ns": 20, "wall_epoch_secs": 20},
                "unknown": 1
            }),
        ),
        (
            &["clock", "compare", "--input", "-"],
            json!({
                "earlier": {"boot_id_hash": boot_a, "boottime_ns": 10, "wall_epoch_secs": 10},
                "now": {"boot_id_hash": boot_a, "boottime_ns": 20, "wall_epoch_secs": 20},
                "deadline": "not-an-object"
            }),
        ),
        (
            &["lease", "check", "--input", "-"],
            json!({
                "lease": {
                    "id": "l1", "owner": "w1", "generation": 1, "reserved_micro_usd": 1,
                    "expires": {"boot_id_hash": boot_a, "boottime_ns": 20, "wall_epoch_secs": 20}
                },
                "now": {"boot_id_hash": boot_a, "boottime_ns": 10, "wall_epoch_secs": 10},
                "unknown": 1
            }),
        ),
        (
            &["budget", "admit", "--input", "-"],
            json!({
                "snapshot": {
                    "fixed_overhead_uusd": 0, "month_spot_spent_uusd": 0,
                    "month_reserved_uusd": 0, "today_spent_uusd": 0,
                    "today_reserved_uusd": 0, "suspect_unreaped_count": 0,
                    "active_lease_count": 0
                },
                "worst_case_uusd": 1,
                "day_of_month": 1,
                "unknown": 1
            }),
        ),
        (
            &["retry", "decide", "--input", "-"],
            json!({
                "base_delay_ms": 100, "max_delay_ms": 500, "max_attempts": 3,
                "jitter_pct": 0, "attempt": 0, "seed_hex": zero_hex, "unknown": 1
            }),
        ),
        (
            &["dataplane", "assess-fs", "--input", "-"],
            json!({"fs_magic": 0xEF53u64, "has_nocow": false, "role": "direct_weight_stream", "unknown": 1}),
        ),
        (
            &["dataplane", "assess-fs", "--input", "-"],
            json!({"fs_magic": 0xEF53u64, "has_nocow": "false", "role": "direct_weight_stream"}),
        ),
        (
            &["dataplane", "validate-gguf", "--input", "-"],
            json!({"alignment": 4096, "data_offset": 4096, "tensor_offsets": [0], "unknown": 1}),
        ),
        (
            &["dataplane", "validate-gguf", "--input", "-"],
            json!({"version": "three", "alignment": 4096, "data_offset": 4096, "tensor_offsets": [0]}),
        ),
        (
            &["seam", "plan", "--input", "-"],
            json!({"endpoints": [{"role": "spindle", "socket_path": "/run/nomos/spindle.sock", "probe": "reachable"}], "unknown": 1}),
        ),
        (
            &["seam", "plan", "--input", "-"],
            json!({"endpoints": [{"role": "spindle", "socket_path": "/run/nomos/spindle.sock", "dev_ingress_addr": 123, "probe": "reachable"}]}),
        ),
        (
            &["halda", "plan-three-tier", "--input", "-"],
            json!({
                "budget": {
                    "t0_vram_budget_bytes": 4096 * mib, "t1_ram_budget_bytes": 7270 * mib,
                    "t1_os_headroom_bytes": 1536 * mib, "t2_nvme_budget_bytes": 65536 * mib,
                    "nvme_odirect_mib_per_s": 3359, "nvme_base_latency_us": 120,
                    "layer0_1_gpu_compute_us": 2500
                },
                "workload": {
                    "t0_trunk_and_attention_bytes": 2400 * mib, "t1_expert_pool_bytes": 4096 * mib,
                    "t1_expert_count": 32, "t2_engram_slab_bytes": 4096 * mib,
                    "engram_step0_read_bytes": 2 * mib
                },
                "unknown": 1
            }),
        ),
        (
            &["halda", "plan", "--input", "-"],
            json!({
                "max_stage_rtt_us": 1500,
                "nodes": [],
                "layers": [],
                "unknown": 1
            }),
        ),
        (
            &["silicon", "preflight", "--input", "-"],
            json!({
                "gpu_arch": "sm_86",
                "tensor_precision": "int8_accum_int32",
                "bar1_bytes": 4096 * mib,
                "vram_bytes": 4096 * mib,
                "usable_os_ram_bytes": 7270 * mib,
                "amd_pstate_epp": "performance",
                "unknown": 1
            }),
        ),
        (
            &["silicon", "preflight", "--input", "-"],
            json!({
                "gpu_arch": "sm_86",
                "tensor_precision": "int8_accum_int32",
                "bar1_bytes": "bad",
                "vram_bytes": 4096 * mib,
                "usable_os_ram_bytes": 7270 * mib,
                "amd_pstate_epp": "performance"
            }),
        ),
        (
            &["silicon", "govern", "--input", "-"],
            json!({
                "requested_phase": "hybrid_moe",
                "observed_sm_clock_mhz": 1350,
                "unknown": 1
            }),
        ),
        (
            &["silicon", "govern", "--input", "-"],
            json!({
                "requested_phase": "hybrid_moe",
                "smu_clocks": "bad",
                "observed_sm_clock_mhz": 1350
            }),
        ),
    ];

    for (args, payload) in cases {
        let out = run_ctl_raw(args, Some(payload.to_string().as_bytes()));
        assert_eq!(
            out.status.code(),
            Some(2),
            "expected exit 2 for {args:?} with payload {payload}, got {:?}",
            out.status.code()
        );
    }
}

#[test]
fn adr0043_mesh_endpoint_admission_cli_pipeline_enforces_invariants() {
    // 1. Admitted private encrypted mesh endpoints (wg-nomos WireGuard ULA fc00::/7 and 10.77.0.0/24).
    let mesh_ok_in = json!({
        "bind_address": "fd4e:6f6d:6f73:1::1",
        "credential_mode_octal": "0400",
        "token_entropy_bytes": 32,
        "token_passed_via_cli_argv": false,
        "idle_unload_secs": 300,
        "vram_free_mib": 256
    });
    let mesh_ok = run_ctl_json(
        &[
            "silicon",
            "admit-mesh-endpoint",
            "--input",
            "-",
            "--format",
            "json",
        ],
        Some(&mesh_ok_in),
        0,
    );
    assert_eq!(mesh_ok["admitted"], true);
    assert_eq!(mesh_ok["assessment"], "satisfied");
    assert_eq!(mesh_ok["address_class"], "private_encrypted_mesh");
    assert_eq!(mesh_ok["auth_required"], true);
    assert_eq!(mesh_ok["auth_valid"], true);
    assert_eq!(mesh_ok["idle_unload_valid"], true);
    assert_eq!(mesh_ok["vram_ready"], true);
    assert_eq!(mesh_ok["reject_reason"], Value::Null);

    let ula_ok = run_ctl_json(
        &["silicon", "admit-mesh-endpoint", "--input", "-"],
        Some(&json!({
            "bind_address": "fd4e:6f6d:6f73:1::2",
            "credential_mode_octal": 384,
            "token_entropy_bytes": 64,
            "token_passed_via_cli_argv": false,
            "idle_unload_secs": 3600,
            "vram_free_mib": 512
        })),
        0,
    );
    assert_eq!(ula_ok["admitted"], true);
    assert_eq!(ula_ok["address_class"], "private_encrypted_mesh");

    let p2p_ok = run_ctl_json(
        &["silicon", "admit-mesh-endpoint", "--input", "-"],
        Some(&json!({
            "bind_address": "10.77.0.2",
            "credential_mode_octal": "0600",
            "token_entropy_bytes": 32,
            "token_passed_via_cli_argv": false,
            "idle_unload_secs": 30,
            "vram_free_mib": 256
        })),
        0,
    );
    assert_eq!(p2p_ok["admitted"], true);
    assert_eq!(p2p_ok["address_class"], "private_encrypted_mesh");

    // 2. Admitted loopback idle-parked endpoint without credentials -> exit 0.
    let loopback_ok = run_ctl_json(
        &["silicon", "admit-mesh-endpoint", "--input", "-"],
        Some(&json!({
            "bind_address": "::1",
            "idle_unload_secs": 300,
            "parked_vram_used_mib": 0
        })),
        0,
    );
    assert_eq!(loopback_ok["admitted"], true);
    assert_eq!(loopback_ok["assessment"], "satisfied");
    assert_eq!(loopback_ok["address_class"], "loopback");
    assert_eq!(loopback_ok["auth_required"], false);
    assert_eq!(loopback_ok["vram_ready"], true);

    // 3. Wildcard and unapproved LAN/public binds -> exit 3, 0 B stderr, variance:broken.
    for (addr, expected_class, expected_reason) in [
        ("0.0.0.0", "wildcard", "wildcard_bind_forbidden"),
        ("::", "wildcard", "wildcard_bind_forbidden"),
        (
            "192.168.1.50",
            "unapproved_exposure",
            "unapproved_bind_exposure",
        ),
        (
            "100.64.0.1",
            "unapproved_exposure",
            "unapproved_bind_exposure",
        ),
        ("8.8.8.8", "unapproved_exposure", "unapproved_bind_exposure"),
    ] {
        let rej = run_ctl_json(
            &["silicon", "admit-mesh-endpoint", "--input", "-"],
            Some(&json!({
                "bind_address": addr,
                "credential_mode_octal": "0400",
                "token_entropy_bytes": 64,
                "token_passed_via_cli_argv": false,
                "idle_unload_secs": 300,
                "vram_free_mib": 1024
            })),
            3,
        );
        assert_eq!(rej["admitted"], false);
        assert_eq!(rej["assessment"], "variance:broken");
        assert_eq!(rej["address_class"], expected_class);
        assert_eq!(rej["reject_reason"], expected_reason);
    }

    // 4. Token passed via CLI argv -> exit 3, variance:broken.
    let mut argv_in = mesh_ok_in.clone();
    argv_in["token_passed_via_cli_argv"] = json!(true);
    let argv_rej = run_ctl_json(
        &["silicon", "admit-mesh-endpoint", "--input", "-"],
        Some(&argv_in),
        3,
    );
    assert_eq!(argv_rej["admitted"], false);
    assert_eq!(argv_rej["assessment"], "variance:broken");
    assert_eq!(argv_rej["reject_reason"], "token_in_cli_argv_forbidden");

    // 5. Unsafe credential mode, low entropy, invalid idle window, low VRAM -> exit 3, variance.
    for (field, val, expected_reason) in [
        (
            "credential_mode_octal",
            json!("0640"),
            "unsafe_credential_mode",
        ),
        (
            "credential_mode_octal",
            json!(0o644),
            "unsafe_credential_mode",
        ),
        (
            "token_entropy_bytes",
            json!(31),
            "insufficient_token_entropy",
        ),
        ("idle_unload_secs", json!(29), "invalid_idle_unload_window"),
        (
            "idle_unload_secs",
            json!(3601),
            "invalid_idle_unload_window",
        ),
        ("vram_free_mib", json!(255), "insufficient_vram_headroom"),
    ] {
        let mut bad = mesh_ok_in.clone();
        bad[field] = val;
        let rej = run_ctl_json(
            &["silicon", "admit-mesh-endpoint", "--input", "-"],
            Some(&bad),
            3,
        );
        assert_eq!(rej["admitted"], false);
        assert_eq!(rej["assessment"], "variance");
        assert_eq!(rej["reject_reason"], expected_reason);
    }

    // 6. Missing telemetry (null/omitted) -> exit 3, indeterminate, 0 B stderr (N13).
    let mut missing = mesh_ok_in.clone();
    missing["credential_mode_octal"] = Value::Null;
    let indet = run_ctl_json(
        &["silicon", "admit-mesh-endpoint", "--input", "-"],
        Some(&missing),
        3,
    );
    assert_eq!(indet["admitted"], false);
    assert_eq!(indet["assessment"], "indeterminate");
    assert_eq!(indet["reject_reason"], "missing_telemetry");

    // 7. Carbon High CLI & JSON hardening -> exit 2.
    for bad_cli in [
        &["silicon", "admit-mesh-endpoint", "--input", "--"][..],
        &[
            "silicon",
            "admit-mesh-endpoint",
            "--input",
            "-",
            "--format",
            "--",
        ][..],
        &[
            "silicon",
            "admit-mesh-endpoint",
            "--input",
            "-",
            "--input",
            "-",
        ][..],
        &[
            "silicon",
            "admit-mesh-endpoint",
            "--input",
            "-",
            "--unknown",
        ][..],
        &["silicon", "admit-mesh-endpoint"][..],
    ] {
        assert_eq!(
            run_ctl_raw(bad_cli, Some(mesh_ok_in.to_string().as_bytes()))
                .status
                .code(),
            Some(2),
            "expected exit 2 for CLI args {bad_cli:?}"
        );
    }

    for bad_json in [
        r#"[]"#,
        r#"{"bind_address":"not-an-ip","idle_unload_secs":300,"vram_free_mib":256}"#,
        r#"{"bind_address":"127.0.0.1:8080","idle_unload_secs":300,"vram_free_mib":256}"#,
        r#"{"bind_address":"fd4e:6f6d:6f73:1::1","credential_mode_octal":"0800","token_entropy_bytes":32,"token_passed_via_cli_argv":false,"idle_unload_secs":300,"vram_free_mib":256}"#,
        r#"{"bind_address":"fd4e:6f6d:6f73:1::1","credential_mode_octal":"0x400","token_entropy_bytes":32,"token_passed_via_cli_argv":false,"idle_unload_secs":300,"vram_free_mib":256}"#,
        r#"{"bind_address":"fd4e:6f6d:6f73:1::1","credential_mode_octal":4096,"token_entropy_bytes":32,"token_passed_via_cli_argv":false,"idle_unload_secs":300,"vram_free_mib":256}"#,
        r#"{"bind_address":"fd4e:6f6d:6f73:1::1","credential_mode_octal":true,"token_entropy_bytes":32,"token_passed_via_cli_argv":false,"idle_unload_secs":300,"vram_free_mib":256}"#,
        r#"{"bind_address":"fd4e:6f6d:6f73:1::1","credential_mode_octal":"0400","token_entropy_bytes":-0,"token_passed_via_cli_argv":false,"idle_unload_secs":300,"vram_free_mib":256}"#,
        r#"{"bind_address":"fd4e:6f6d:6f73:1::1","credential_mode_octal":"0400","token_entropy_bytes":32,"token_passed_via_cli_argv":false,"idle_unload_secs":-1e-400,"vram_free_mib":256}"#,
        r#"{"bind_address":"fd4e:6f6d:6f73:1::1","credential_mode_octal":"0400","token_entropy_bytes":32,"token_passed_via_cli_argv":false,"idle_unload_secs":-1e-60,"vram_free_mib":256}"#,
        r#"{"bind_address":"0.0.0.0","bind_address":"127.0.0.1","idle_unload_secs":300,"vram_free_mib":256}"#,
        r#"{"bind_address":"127.0.0.1","idle_unload_secs":300,"vram_free_mib":256,"unknown_key":1}"#,
        r#"{"bind_address":"127.0.0.1","token_passed_via_cli_argv":"false","idle_unload_secs":300,"vram_free_mib":256}"#,
        r#"{"bind_address":"127.0.0.1","idle_unload_secs":300,"vram_free_mib":"256"}"#,
    ] {
        assert_eq!(
            run_ctl_raw(
                &["silicon", "admit-mesh-endpoint", "--input", "-"],
                Some(bad_json.as_bytes()),
            )
            .status
            .code(),
            Some(2),
            "expected exit 2 for bad JSON {bad_json}"
        );
    }
}

#[test]
fn carbon_audit_regression_bounded_json_input_and_f32_neg_zero() {
    // 1. Oversized 600 MB sparse file rejected fail-closed with exit 2 (never OOM exit 1).
    let sparse_path = std::env::temp_dir().join(format!(
        "nomos-ctl-sparse-oom-guard-{}.json",
        std::process::id()
    ));
    let file = fs::File::create(&sparse_path).expect("create sparse json");
    file.set_len(600_000_000).expect("set 600MB sparse len");
    drop(file);

    let sparse_path_str = sparse_path.to_str().expect("utf8 path").to_owned();
    let sparse_out = run_ctl_raw(
        &[
            "silicon",
            "admit-mesh-endpoint",
            "--input",
            &sparse_path_str,
            "--format",
            "json",
        ],
        None,
    );
    let _ = fs::remove_file(&sparse_path);
    assert_eq!(
        sparse_out.status.code(),
        Some(2),
        "600 MB sparse file must exit 2, got {:?}\nstderr={}",
        sparse_out.status.code(),
        String::from_utf8_lossy(&sparse_out.stderr)
    );
    assert!(sparse_out.stdout.is_empty());

    // 2. Oversized >16 MiB piped stdin rejected fail-closed with exit 2 (never OOM exit 1).
    let oversized_stdin = vec![b' '; 16 * 1024 * 1024 + 64];
    let pipe_out = run_ctl_raw(
        &[
            "silicon",
            "admit-mesh-endpoint",
            "--input",
            "-",
            "--format",
            "json",
        ],
        Some(&oversized_stdin),
    );
    assert_eq!(
        pipe_out.status.code(),
        Some(2),
        ">16 MiB stdin must exit 2, got {:?}\nstderr={}",
        pipe_out.status.code(),
        String::from_utf8_lossy(&pipe_out.stderr)
    );
    assert!(pipe_out.stdout.is_empty());

    // 3. f32 negative-zero underflow (`-1e-60`) rejected globally in JSON input -> exit 2.
    let f32_neg_zero = run_ctl_raw(
        &["silicon", "guard-interference", "--input", "-"],
        Some(
            br#"{"dram_channels":1,"cpu_microarch":"amd_zen3","lsf_stream_op":"vmovntdqa","lsf_enabled":true,"rcl_enabled":true,"cows_enabled":true,"cows_kernel":"fp32_bushy_tree_wy","cows_max_tree_depth":-1e-60,"lar_enabled":true}"#,
        ),
    );
    assert_eq!(f32_neg_zero.status.code(), Some(2));
}

#[test]
fn adr0044_moiric_ratchet_and_realm_custody_cli_pipeline_enforces_invariants() {
    let ok_in = json!({
        "incumbent_ns_per_tok": 20_000_000u64,
        "candidate_ns_per_tok": 19_900_000u64,
        "incumbent_dual_rail_uj_per_task": 1_000_000u64,
        "candidate_dual_rail_uj_per_task": 1_005_000u64,
        "eval_nll_delta_micro_nats": 500i64,
        "vram_free_serving_mib": 500u32,
        "vram_idle_parked_mib": 0u32,
        "unpinned_power_verified": true,
        "realm_exposure": "public-internet",
        "private_vault_fds_open": 0u32,
        "public_db_readonly": true,
        "mutation_routes_enabled": false,
        "public_to_private_citations": 0u32
    });

    // 1. Admitted PublicInternet promotion -> exit 0, 0 B stderr.
    let ok_out = run_ctl_json(
        &[
            "silicon",
            "admit-ratchet-promotion",
            "--input",
            "-",
            "--format",
            "json",
        ],
        Some(&ok_in),
        0,
    );
    assert_eq!(ok_out["admitted"], true);
    assert_eq!(ok_out["assessment"], "satisfied");
    assert_eq!(ok_out["realm_exposure"], "public-internet");
    assert_eq!(ok_out["ratchet_monotonic_improvement"], true);
    assert_eq!(ok_out["ratchet_non_regressing"], true);
    assert_eq!(ok_out["realm_custody_verified"], true);
    assert_eq!(ok_out["reject_reason"], Value::Null);

    // 2. PrivateMesh scope admitted without public custody fields -> exit 0.
    let priv_out = run_ctl_json(
        &["silicon", "admit-ratchet-promotion", "--input", "-"],
        Some(&json!({
            "incumbent_ns_per_tok": 20_000_000u64,
            "candidate_ns_per_tok": 19_900_000u64,
            "incumbent_dual_rail_uj_per_task": 1_000_000u64,
            "candidate_dual_rail_uj_per_task": 1_000_000u64,
            "eval_nll_delta_micro_nats": -100i64,
            "vram_free_serving_mib": 600u32,
            "vram_idle_parked_mib": 0u32,
            "unpinned_power_verified": true,
            "realm_exposure": "private-mesh"
        })),
        0,
    );
    assert_eq!(priv_out["admitted"], true);
    assert_eq!(priv_out["realm_exposure"], "private-mesh");

    // 3. Domain rejections (custody & promotion guardrails) -> exit 3, 0 B stderr, variance:broken.
    for (field, val, expected_reason) in [
        ("private_vault_fds_open", json!(1), "private_vault_fd_leak"),
        ("public_db_readonly", json!(false), "public_db_not_readonly"),
        (
            "mutation_routes_enabled",
            json!(true),
            "mutation_routes_enabled",
        ),
        (
            "public_to_private_citations",
            json!(1),
            "public_to_private_citation_leak",
        ),
        (
            "unpinned_power_verified",
            json!(false),
            "unpinned_power_unverified",
        ),
        (
            "eval_nll_delta_micro_nats",
            json!(501),
            "eval_nll_regression_exceeded",
        ),
        (
            "vram_free_serving_mib",
            json!(499),
            "insufficient_serving_vram_reserve",
        ),
        (
            "vram_idle_parked_mib",
            json!(1),
            "idle_parked_vram_non_zero",
        ),
        (
            "candidate_ns_per_tok",
            json!(20_100_001u64),
            "silicon_metric_regressed",
        ),
        (
            "candidate_dual_rail_uj_per_task",
            json!(1_005_001u64),
            "silicon_metric_regressed",
        ),
    ] {
        let mut bad = ok_in.clone();
        bad[field] = val;
        let rej = run_ctl_json(
            &["silicon", "admit-ratchet-promotion", "--input", "-"],
            Some(&bad),
            3,
        );
        assert_eq!(rej["admitted"], false);
        assert_eq!(rej["assessment"], "variance:broken");
        assert_eq!(rej["reject_reason"], expected_reason);
    }

    // 4. Omitted telemetry -> exit 3, indeterminate, 0 B stderr (N13).
    let mut missing = ok_in.clone();
    missing
        .as_object_mut()
        .expect("object")
        .remove("unpinned_power_verified");
    let indet = run_ctl_json(
        &["silicon", "admit-ratchet-promotion", "--input", "-"],
        Some(&missing),
        3,
    );
    assert_eq!(indet["admitted"], false);
    assert_eq!(indet["assessment"], "indeterminate");
    assert_eq!(indet["reject_reason"], "missing_telemetry");

    // 5. Carbon High JSON hardening (incl. explicit null & u32 overflow) -> exit 2, 0 B stderr in JSON mode.
    for bad_json in [
        r#"[]"#,
        r#"{"realm_exposure":"invalid-scope"}"#,
        r#"{"realm_exposure":null}"#,
        r#"{"incumbent_ns_per_tok":null}"#,
        r#"{"eval_nll_delta_micro_nats":null}"#,
        r#"{"vram_free_serving_mib":null}"#,
        r#"{"vram_free_serving_mib":4294967296}"#,
        r#"{"unpinned_power_verified":null}"#,
        r#"{"realm_exposure":"public-internet","unknown_key":1}"#,
        r#"{"realm_exposure":"public-internet","realm_exposure":"private-mesh"}"#,
        r#"{"incumbent_ns_per_tok":-0}"#,
        r#"{"incumbent_ns_per_tok":-1e-60}"#,
        r#"{"eval_nll_delta_micro_nats":1.5}"#,
    ] {
        let out = run_ctl_raw(
            &[
                "silicon",
                "admit-ratchet-promotion",
                "--input",
                "-",
                "--format",
                "json",
            ],
            Some(bad_json.as_bytes()),
        );
        assert_eq!(
            out.status.code(),
            Some(2),
            "expected exit 2 for bad JSON {bad_json}"
        );
        assert!(
            out.stderr.is_empty(),
            "expected 0 B stderr in JSON mode for {bad_json}, got: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let parsed: Value = serde_json::from_slice(&out.stdout).expect("structured JSON error");
        assert_eq!(parsed["ok"], false);
        assert_eq!(parsed["error_code"], "invalid_input");
    }

    // Text mode usage error still exits 2 with 0 B stdout.
    let bad_text = run_ctl_raw(
        &[
            "silicon",
            "admit-ratchet-promotion",
            "--input",
            "-",
            "--format",
            "text",
        ],
        Some(br#"{"unpinned_power_verified":null}"#),
    );
    assert_eq!(bad_text.status.code(), Some(2));
    assert!(bad_text.stdout.is_empty());

    // Bounded >16 MiB stdin in JSON mode -> exit 2, 0 B stderr, structured JSON on stdout.
    let oversized_stdin = vec![b' '; 16 * 1024 * 1024 + 64];
    let over_out = run_ctl_raw(
        &[
            "silicon",
            "admit-ratchet-promotion",
            "--input",
            "-",
            "--format",
            "json",
        ],
        Some(&oversized_stdin),
    );
    assert_eq!(over_out.status.code(), Some(2));
    assert!(over_out.stderr.is_empty());
    let over_json: Value = serde_json::from_slice(&over_out.stdout).expect("structured JSON error");
    assert_eq!(over_json["ok"], false);
    assert_eq!(over_json["error_code"], "invalid_input");

    // 6. Pre-open Unix FIFO rejection -> exit 1 without blocking.
    let dir = std::env::temp_dir().join(format!("nomos-ctl-fifo-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create fifo scratch dir");
    let fifo = dir.join("input.fifo");
    let status = Command::new("mkfifo")
        .arg(&fifo)
        .status()
        .expect("run mkfifo");
    assert!(status.success(), "mkfifo succeeded");
    let fifo_out = run_ctl_raw(
        &[
            "silicon",
            "admit-ratchet-promotion",
            "--input",
            fifo.to_str().expect("utf8 fifo path"),
            "--format",
            "json",
        ],
        None,
    );
    let _ = fs::remove_dir_all(&dir);
    assert_eq!(fifo_out.status.code(), Some(1));
    assert!(fifo_out.stdout.is_empty());
}

#[test]
fn observability_plan_store_and_verify_barrier_cli_enforces_contracts() {
    let valid_store = json!({
        "data_root": "/var/lib/fabrico11y",
        "detached_persistent_disk": true,
        "mount_is_tmpfs": false,
        "quota_bytes": 17_179_869_184u64,
        "projection_quota_bytes": 17_179_869_184u64,
        "listen_addr": "fd4e:6f6d:6f73::11",
        "listen_port": 17_440,
        "max_connections": 32,
        "termination_action": "STOP",
        "auto_delete_data_disk": false,
        "origins": [
            {
                "origin_id": "g15-01",
                "credential_file": "/etc/nomos/spindle/g15-01.tok"
            },
            {
                "origin_id": "blade",
                "credential_file": "/etc/nomos/spindle/blade.tok"
            }
        ]
    });
    let plan_ok = run_ctl_json(
        &["observability", "plan-store", "--input", "-"],
        Some(&valid_store),
        0,
    );
    assert_eq!(plan_ok["ok"], true);
    assert_eq!(plan_ok["canonical_dir"], "/var/lib/fabrico11y/canonical");
    assert_eq!(plan_ok["projection_dir"], "/var/lib/fabrico11y/projection");
    assert_eq!(plan_ok["telemetry_dir"], "/var/lib/fabrico11y/telemetry");
    assert_eq!(plan_ok["listen_endpoint"], "[fd4e:6f6d:6f73::11]:17440");
    assert_eq!(plan_ok["max_connections"], 32);
    assert_eq!(plan_ok["termination_action"], "STOP");
    assert_eq!(plan_ok["auto_delete_data_disk"], false);
    assert_eq!(plan_ok["enrolled_origins"][0]["origin_id"], "blade");
    assert_eq!(plan_ok["enrolled_origins"][1]["origin_id"], "g15-01");
    assert_eq!(
        plan_ok["reader_credential_file"],
        "/var/lib/fabrico11y/credentials/reader.tok"
    );
    assert_eq!(
        plan_ok["server_config"]["listen"],
        "[fd4e:6f6d:6f73::11]:17440"
    );
    assert_eq!(
        plan_ok["server_config"]["storage"],
        "/var/lib/fabrico11y/canonical"
    );
    assert_eq!(
        plan_ok["server_config"]["projection"],
        "/var/lib/fabrico11y/projection"
    );
    assert_eq!(
        plan_ok["server_config"]["reader_credential_file"],
        "/var/lib/fabrico11y/credentials/reader.tok"
    );
    assert!(plan_ok["server_config"]["engine_endpoint"].is_null());
    assert_eq!(plan_ok["server_config"]["max_connections"], 32);
    assert_eq!(plan_ok["server_config"]["nodes"][0]["origin"], "blade");
    assert_eq!(
        plan_ok["server_config"]["nodes"][0]["credential_file"],
        "/etc/nomos/spindle/blade.tok"
    );

    // Domain rejection on wildcard 0.0.0.0 -> exit 3, 0 B stderr.
    let mut bad_listen = valid_store.clone();
    bad_listen["listen_addr"] = json!("0.0.0.0");
    let plan_rej = run_ctl_json(
        &["observability", "plan-store", "--input", "-"],
        Some(&bad_listen),
        3,
    );
    assert_eq!(plan_rej["ok"], false);
    assert_eq!(plan_rej["reject_reason"], "unapproved_listen_address");

    // Verify-barrier happy path -> exit 0.
    let valid_barrier = json!({
        "authority_match": true,
        "origin_enrolled": true,
        "observed_gaps": 0,
        "truncated": false,
        "required_record_id": 104,
        "canonical_frontier": 108,
        "projection_frontier": 108
    });
    let barrier_ok = run_ctl_json(
        &["observability", "verify-barrier", "--input", "-"],
        Some(&valid_barrier),
        0,
    );
    assert_eq!(barrier_ok["ok"], true);
    assert_eq!(barrier_ok["checkable"], true);
    assert_eq!(barrier_ok["assessment"], "satisfied");
    assert!(barrier_ok["reject_reason"].is_null());

    // Verify-barrier fail-closed rejections -> exit 3, 0 B stderr.
    let mut behind_proj = valid_barrier.clone();
    behind_proj["projection_frontier"] = json!(107);
    let barrier_rej = run_ctl_json(
        &["observability", "verify-barrier", "--input", "-"],
        Some(&behind_proj),
        3,
    );
    assert_eq!(barrier_rej["ok"], false);
    assert_eq!(barrier_rej["checkable"], false);
    assert_eq!(barrier_rej["assessment"], "variance");
    assert_eq!(barrier_rej["variance"], "broken");
    assert_eq!(barrier_rej["reject_reason"], "projection_behind_canonical");

    // Unknown field -> exit 2 usage error.
    let mut unknown_key = valid_barrier;
    unknown_key["unexpected"] = json!(true);
    let bad_usage = run_ctl_raw(
        &["observability", "verify-barrier", "--input", "-"],
        Some(unknown_key.to_string().as_bytes()),
    );
    assert_eq!(bad_usage.status.code(), Some(2));

    // GCE VIRTIO_SCSI Stage-1 boot reproducibility contract: `nomos-fabrico11y-01` initrd
    // MUST bundle `"sd_mod"` alongside `"virtio_scsi"` so `/dev/sd*` persistent disks enumerate.
    let flake_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../flake.nix");
    let flake_raw = fs::read_to_string(&flake_path).expect("read workspace flake.nix");
    let (_, after_host) = flake_raw
        .split_once("nomos-fabrico11y-01 =")
        .expect("nomos-fabrico11y-01 nixosConfiguration present");
    let (_, after_initrd) = after_host
        .split_once("boot.initrd.availableKernelModules = [")
        .expect("nomos-fabrico11y-01 boot.initrd.availableKernelModules list present");
    let (initrd_list, _) = after_initrd
        .split_once("];")
        .expect("closed availableKernelModules list");
    assert!(
        initrd_list.contains("\"virtio_scsi\"") && initrd_list.contains("\"sd_mod\""),
        "nomos-fabrico11y-01 initrd must include both `virtio_scsi` and `sd_mod`; got:\n{initrd_list}"
    );
}
