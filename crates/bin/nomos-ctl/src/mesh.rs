//! `nomos-ctl mesh` subcommand parsing and execution (`enroll`, `admit`, `revoke`,
//! `ipv4-bridge`, `status`).

use nomos_app::capabilities::derive_mesh_ula;
use nomos_app::mesh::{MeshAppError, admit, enroll, revoke};
use nomos_cloud::{validate_gcp_project_id, validate_gcp_resource_name};
use nomos_core::mesh::address::{MESH_ULA_CIDR, derive_node_ipv6, format_ipv6};
use nomos_core::mesh::policy::WG_INTERFACE_NAME;
use nomos_core::mesh::topology::{
    Ipv4BridgeError, Ipv4BridgeInput, Ipv4BridgeState, MeshCanon, MeshNodeSpec, MeshRole,
    step_ipv4_bridge,
};
use nomos_core::offload::budget::BudgetSnapshot;
use nomos_core::resource::Digest;
use nomos_core::time::ClockStamp;
use nomos_mesh_wireguard::{InMemoryNetlinkTransport, KernelWireGuardControl};
use nomos_substrate_linux::boot_clock::current_clock_stamp;
use serde_json::{Value, json};

use crate::io::{IoOptions, parse_format, read_input_json};
use crate::{CliError, set_once, take_flag_value};

/// Parsed `nomos-ctl mesh ...` subcommands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MeshCommand {
    /// Report mesh ULA prefix and kernel-WireGuard control-plane status.
    Status,
    /// Deterministically derive a node's RFC 4193 ULA IPv6 address (ADR 0040).
    DeriveUla {
        /// Logical node identifier (optional when supplied via `--input`).
        node_id: Option<String>,
        /// 16-bit site identifier (defaults to `1`).
        site_id: Option<u16>,
        /// Optional 64-char hex public-key digest (derived from `node_id` when omitted).
        pubkey_hex: Option<String>,
        /// Shared stream I/O options (`--input`, `--output`, `--format`).
        io: IoOptions,
    },
    /// Enroll a node into a mesh Canon and emit its derived RFC 4193 ULA IPv6 address.
    Enroll {
        /// Canonical node identifier.
        node_id: String,
        /// 16-bit site identifier.
        site_id: u16,
        /// Topological role (`hub`, `edge`, or `ephemeral`).
        role: MeshRole,
        /// 64-char hex WireGuard public-key digest.
        pubkey_hex: String,
        /// Optional public `host:port` endpoint.
        endpoint: Option<String>,
    },
    /// Converge a peer set onto the kernel-WireGuard control plane.
    Admit {
        /// WireGuard interface name (defaults to `wg-nomos`).
        interface: String,
        /// Local node identifier.
        local_node: String,
        /// Desired peer specifications.
        peers: Vec<MeshNodeSpec>,
    },
    /// Revoke a node from the mesh Canon and converge the updated peer set.
    Revoke {
        /// WireGuard interface name (defaults to `wg-nomos`).
        interface: String,
        /// Local node identifier.
        local_node: String,
        /// Target node identifier to revoke.
        target_node: String,
        /// Current peer specifications.
        peers: Vec<MeshNodeSpec>,
    },
    /// Evaluate or step a leased on-demand IPv4 bridge transition bounded by `ClockStamp`.
    Ipv4Bridge {
        /// Bridge action (`attach`, `detach`, or `status`).
        action: String,
        /// GCP project ID.
        project_id: String,
        /// GCP zone.
        zone: String,
        /// Hub instance name.
        instance_name: String,
        /// Network interface name (defaults to `nic0`).
        network_interface: String,
        /// Access config name (defaults to `nomos-ipv4-bridge`).
        access_config_name: String,
        /// Lease TTL in seconds for `attach` (defaults to `1800`).
        ttl_secs: u64,
    },
}

fn parse_role(raw: &str) -> Result<MeshRole, CliError> {
    match raw {
        "hub" => Ok(MeshRole::Hub),
        "edge" => Ok(MeshRole::Edge),
        "ephemeral" => Ok(MeshRole::Ephemeral),
        other => Err(CliError::Usage(format!(
            "invalid --role `{other}` (expected hub|edge|ephemeral)"
        ))),
    }
}

fn role_label(role: MeshRole) -> &'static str {
    match role {
        MeshRole::Hub => "hub",
        MeshRole::Edge => "edge",
        MeshRole::Ephemeral => "ephemeral",
    }
}

/// Parses `<node_id>:<site_id>:<role>:<pubkey_hex>[:<endpoint>]`.
fn parse_peer_spec(raw: &str) -> Result<MeshNodeSpec, CliError> {
    let mut parts = raw.splitn(5, ':');
    let node_id = parts
        .next()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| CliError::Usage(format!("invalid --peer `{raw}`: missing node_id")))?;
    let site_raw = parts
        .next()
        .ok_or_else(|| CliError::Usage(format!("invalid --peer `{raw}`: missing site_id")))?;
    let site_id = site_raw
        .parse::<u16>()
        .map_err(|_| CliError::Usage(format!("invalid --peer `{raw}`: bad site_id")))?;
    let role_raw = parts
        .next()
        .ok_or_else(|| CliError::Usage(format!("invalid --peer `{raw}`: missing role")))?;
    let role = parse_role(role_raw)?;
    let pubkey_hex = parts
        .next()
        .ok_or_else(|| CliError::Usage(format!("invalid --peer `{raw}`: missing pubkey_hex")))?;
    let pubkey_digest = Digest::from_hex(pubkey_hex)
        .map_err(|_| CliError::Usage(format!("invalid --peer `{raw}`: bad 64-hex pubkey")))?;
    let endpoint = parts.next().filter(|s| !s.is_empty()).map(str::to_owned);
    Ok(MeshNodeSpec {
        node_id: node_id.to_owned(),
        site_id,
        pubkey_digest,
        role,
        endpoint,
        revoked: false,
    })
}

/// Parses `nomos-ctl mesh <subcommand> ...` arguments.
///
/// Complexity: $O(\lvert A \rvert)$ in the number of CLI arguments; $O(\lvert A \rvert)$ auxiliary space.
pub fn parse_mesh_args(args: &[String]) -> Result<MeshCommand, CliError> {
    let Some(sub) = args.first().map(String::as_str) else {
        return Err(CliError::Usage(
            "usage: nomos-ctl mesh <enroll|admit|revoke|ipv4-bridge|status>".to_owned(),
        ));
    };
    match sub {
        "status" if args.len() == 1 => Ok(MeshCommand::Status),
        "status" => Err(CliError::Usage("usage: nomos-ctl mesh status".to_owned())),
        "derive-ula" => parse_derive_ula_args(&args[1..]),
        "enroll" => parse_enroll_args(&args[1..]),
        "admit" => parse_admit_args(&args[1..]),
        "revoke" => parse_revoke_args(&args[1..]),
        "ipv4-bridge" => parse_ipv4_bridge_args(&args[1..]),
        other => Err(CliError::Usage(format!(
            "unknown mesh subcommand `{other}` (expected derive-ula|enroll|admit|revoke|ipv4-bridge|status)"
        ))),
    }
}

fn parse_derive_ula_args(args: &[String]) -> Result<MeshCommand, CliError> {
    let mut node_id = None;
    let mut site_id = None;
    let mut pubkey_hex = None;
    let mut io = IoOptions::default();
    let mut format = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--node-id" | "--node" => {
                set_once(
                    &mut node_id,
                    take_flag_value(args, &mut i, "--node-id")?,
                    "--node-id",
                )?;
            }
            "--site-id" => {
                let raw = take_flag_value(args, &mut i, "--site-id")?;
                let parsed = raw
                    .parse::<u16>()
                    .map_err(|_| CliError::Usage(format!("invalid --site-id `{raw}`")))?;
                set_once(&mut site_id, parsed, "--site-id")?;
            }
            "--pubkey-hex" => set_once(
                &mut pubkey_hex,
                take_flag_value(args, &mut i, "--pubkey-hex")?,
                "--pubkey-hex",
            )?,
            "--input" => set_once(
                &mut io.input,
                take_flag_value(args, &mut i, "--input")?,
                "--input",
            )?,
            "--output" => set_once(
                &mut io.output,
                take_flag_value(args, &mut i, "--output")?,
                "--output",
            )?,
            "--format" => set_once(
                &mut format,
                parse_format(&take_flag_value(args, &mut i, "--format")?)?,
                "--format",
            )?,
            other => {
                return Err(CliError::Usage(format!(
                    "unknown flag `{other}` for mesh derive-ula"
                )));
            }
        }
        i += 1;
    }
    io.format = format.unwrap_or_default();
    match (&node_id, &io.input) {
        (Some(_), Some(_)) => {
            return Err(CliError::Usage(
                "mesh derive-ula accepts either --node-id or --input, not both".to_owned(),
            ));
        }
        (None, None) => {
            return Err(CliError::Usage(
                "mesh derive-ula requires --node-id <id> or --input <path|->".to_owned(),
            ));
        }
        _ => {}
    }
    Ok(MeshCommand::DeriveUla {
        node_id,
        site_id,
        pubkey_hex,
        io,
    })
}

fn deterministic_node_digest(node_id: &str) -> Digest {
    const SEEDS: [u64; 4] = [
        0xcbf2_9ce4_8422_2325,
        0xaf63_dc4c_8601_ec8c,
        0x1000_0000_01b3_55aa,
        0x9e37_79b9_7f4a_7c15,
    ];
    let mut out = [0u8; 32];
    for (lane, seed) in SEEDS.iter().enumerate() {
        let mut h = *seed;
        for byte in node_id.as_bytes() {
            h ^= u64::from(*byte);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
        out[lane * 8..(lane + 1) * 8].copy_from_slice(&h.to_be_bytes());
    }
    Digest::from_bytes(out)
}

fn parse_enroll_args(args: &[String]) -> Result<MeshCommand, CliError> {
    let mut node_id = None;
    let mut site_id = None;
    let mut role = None;
    let mut pubkey_hex = None;
    let mut endpoint = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--node" => set_once(
                &mut node_id,
                take_flag_value(args, &mut i, "--node")?,
                "--node",
            )?,
            "--site-id" => {
                let raw = take_flag_value(args, &mut i, "--site-id")?;
                let parsed = raw
                    .parse::<u16>()
                    .map_err(|_| CliError::Usage(format!("invalid --site-id `{raw}`")))?;
                set_once(&mut site_id, parsed, "--site-id")?;
            }
            "--role" => set_once(
                &mut role,
                parse_role(&take_flag_value(args, &mut i, "--role")?)?,
                "--role",
            )?,
            "--pubkey-hex" => set_once(
                &mut pubkey_hex,
                take_flag_value(args, &mut i, "--pubkey-hex")?,
                "--pubkey-hex",
            )?,
            "--endpoint" => set_once(
                &mut endpoint,
                take_flag_value(args, &mut i, "--endpoint")?,
                "--endpoint",
            )?,
            other => {
                return Err(CliError::Usage(format!(
                    "unknown flag `{other}` for mesh enroll"
                )));
            }
        }
        i += 1;
    }
    Ok(MeshCommand::Enroll {
        node_id: node_id.ok_or_else(|| CliError::Usage("mesh enroll requires --node".into()))?,
        site_id: site_id.ok_or_else(|| CliError::Usage("mesh enroll requires --site-id".into()))?,
        role: role.ok_or_else(|| CliError::Usage("mesh enroll requires --role".into()))?,
        pubkey_hex: pubkey_hex
            .ok_or_else(|| CliError::Usage("mesh enroll requires --pubkey-hex".into()))?,
        endpoint,
    })
}

fn parse_admit_args(args: &[String]) -> Result<MeshCommand, CliError> {
    let mut interface = None;
    let mut local_node = None;
    let mut peers = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--interface" => set_once(
                &mut interface,
                take_flag_value(args, &mut i, "--interface")?,
                "--interface",
            )?,
            "--local-node" => set_once(
                &mut local_node,
                take_flag_value(args, &mut i, "--local-node")?,
                "--local-node",
            )?,
            "--peer" => peers.push(parse_peer_spec(&take_flag_value(args, &mut i, "--peer")?)?),
            other => {
                return Err(CliError::Usage(format!(
                    "unknown flag `{other}` for mesh admit"
                )));
            }
        }
        i += 1;
    }
    Ok(MeshCommand::Admit {
        interface: interface.unwrap_or_else(|| WG_INTERFACE_NAME.to_owned()),
        local_node: local_node
            .ok_or_else(|| CliError::Usage("mesh admit requires --local-node".into()))?,
        peers,
    })
}

fn parse_revoke_args(args: &[String]) -> Result<MeshCommand, CliError> {
    let mut interface = None;
    let mut local_node = None;
    let mut target_node = None;
    let mut peers = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--interface" => set_once(
                &mut interface,
                take_flag_value(args, &mut i, "--interface")?,
                "--interface",
            )?,
            "--local-node" => set_once(
                &mut local_node,
                take_flag_value(args, &mut i, "--local-node")?,
                "--local-node",
            )?,
            "--target" => set_once(
                &mut target_node,
                take_flag_value(args, &mut i, "--target")?,
                "--target",
            )?,
            "--peer" => peers.push(parse_peer_spec(&take_flag_value(args, &mut i, "--peer")?)?),
            other => {
                return Err(CliError::Usage(format!(
                    "unknown flag `{other}` for mesh revoke"
                )));
            }
        }
        i += 1;
    }
    Ok(MeshCommand::Revoke {
        interface: interface.unwrap_or_else(|| WG_INTERFACE_NAME.to_owned()),
        local_node: local_node
            .ok_or_else(|| CliError::Usage("mesh revoke requires --local-node".into()))?,
        target_node: target_node
            .ok_or_else(|| CliError::Usage("mesh revoke requires --target".into()))?,
        peers,
    })
}

fn parse_ipv4_bridge_args(args: &[String]) -> Result<MeshCommand, CliError> {
    let mut action = None;
    let mut project_id = None;
    let mut zone = None;
    let mut instance_name = None;
    let mut network_interface = None;
    let mut access_config_name = None;
    let mut ttl_secs = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--action" => set_once(
                &mut action,
                take_flag_value(args, &mut i, "--action")?,
                "--action",
            )?,
            "--project" => set_once(
                &mut project_id,
                take_flag_value(args, &mut i, "--project")?,
                "--project",
            )?,
            "--zone" => set_once(
                &mut zone,
                take_flag_value(args, &mut i, "--zone")?,
                "--zone",
            )?,
            "--instance" => set_once(
                &mut instance_name,
                take_flag_value(args, &mut i, "--instance")?,
                "--instance",
            )?,
            "--nic" => set_once(
                &mut network_interface,
                take_flag_value(args, &mut i, "--nic")?,
                "--nic",
            )?,
            "--access-config" => set_once(
                &mut access_config_name,
                take_flag_value(args, &mut i, "--access-config")?,
                "--access-config",
            )?,
            "--ttl-secs" => {
                let raw = take_flag_value(args, &mut i, "--ttl-secs")?;
                let parsed = raw
                    .parse::<u64>()
                    .map_err(|_| CliError::Usage(format!("invalid --ttl-secs `{raw}`")))?;
                set_once(&mut ttl_secs, parsed, "--ttl-secs")?;
            }
            other => {
                return Err(CliError::Usage(format!(
                    "unknown flag `{other}` for mesh ipv4-bridge"
                )));
            }
        }
        i += 1;
    }
    let action = action.ok_or_else(|| {
        CliError::Usage("mesh ipv4-bridge requires --action <attach|detach|status>".into())
    })?;
    if !matches!(action.as_str(), "attach" | "detach" | "status") {
        return Err(CliError::Usage(format!(
            "invalid --action `{action}` (expected attach|detach|status)"
        )));
    }
    Ok(MeshCommand::Ipv4Bridge {
        action,
        project_id: project_id
            .ok_or_else(|| CliError::Usage("mesh ipv4-bridge requires --project".into()))?,
        zone: zone.ok_or_else(|| CliError::Usage("mesh ipv4-bridge requires --zone".into()))?,
        instance_name: instance_name
            .ok_or_else(|| CliError::Usage("mesh ipv4-bridge requires --instance".into()))?,
        network_interface: network_interface.unwrap_or_else(|| "nic0".to_owned()),
        access_config_name: access_config_name.unwrap_or_else(|| "nomos-ipv4-bridge".to_owned()),
        ttl_secs: ttl_secs.unwrap_or(1800),
    })
}

fn map_mesh_err(err: MeshAppError) -> CliError {
    CliError::Usage(err.to_string())
}

/// Executes a parsed [`MeshCommand`] and returns its JSON output value.
///
/// Complexity: $O((\lvert P \rvert + \lvert O \rvert) \log (\lvert P \rvert + \lvert O \rvert) + b)$
/// for `admit`/`revoke` and $O(1)$ for `status`/`ipv4-bridge`.
pub fn execute_mesh(cmd: &MeshCommand) -> Result<Value, CliError> {
    match cmd {
        MeshCommand::Status => Ok(json!({
            "ula_prefix": MESH_ULA_CIDR,
            "interface": WG_INTERFACE_NAME,
            "control_plane": "kernel-wireguard-ipv6",
            "status": "ready",
        })),
        MeshCommand::DeriveUla {
            node_id,
            site_id,
            pubkey_hex,
            io,
        } => {
            let input_val = match &io.input {
                Some(src) => Some(read_input_json(src)?),
                None => None,
            };
            let resolved_node = node_id
                .clone()
                .or_else(|| {
                    input_val
                        .as_ref()
                        .and_then(|v| v.get("node_id"))
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                })
                .ok_or_else(|| CliError::Usage("mesh derive-ula requires `node_id`".to_owned()))?;
            let resolved_site = site_id
                .or_else(|| {
                    input_val
                        .as_ref()
                        .and_then(|v| v.get("site_id"))
                        .and_then(Value::as_u64)
                        .and_then(|s| u16::try_from(s).ok())
                })
                .unwrap_or(1);
            let resolved_hex = pubkey_hex.clone().or_else(|| {
                input_val
                    .as_ref()
                    .and_then(|v| v.get("pubkey_hex"))
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            });
            let digest = match resolved_hex {
                Some(hex) => Digest::from_hex(&hex)
                    .map_err(|_| CliError::Usage("invalid 64-hex --pubkey-hex".to_owned()))?,
                None => deterministic_node_digest(&resolved_node),
            };
            let derived = derive_mesh_ula(&resolved_node, resolved_site, digest);
            Ok(json!({
                "node_id": derived.node_id,
                "site_id": derived.site_id,
                "ula_prefix": derived.ula_prefix_cidr,
                "ula_ipv6": derived.ipv6_text,
            }))
        }
        MeshCommand::Enroll {
            node_id,
            site_id,
            role,
            pubkey_hex,
            endpoint,
        } => {
            let pubkey_digest = Digest::from_hex(pubkey_hex)
                .map_err(|_| CliError::Usage("invalid 64-hex --pubkey-hex".to_owned()))?;
            let spec = MeshNodeSpec {
                node_id: node_id.clone(),
                site_id: *site_id,
                pubkey_digest,
                role: *role,
                endpoint: endpoint.clone(),
                revoked: false,
            };
            let canon = enroll(Vec::new(), Vec::new(), spec).map_err(map_mesh_err)?;
            let ip = derive_node_ipv6(*site_id, pubkey_digest);
            Ok(json!({
                "node_id": node_id,
                "site_id": site_id,
                "role": role_label(*role),
                "ula_ipv6": format_ipv6(ip),
                "endpoint": endpoint,
                "enrolled_count": canon.nodes().len(),
            }))
        }
        MeshCommand::Admit {
            interface,
            local_node,
            peers,
        } => {
            let canon = MeshCanon::new(peers.clone(), Vec::new());
            let ctrl = KernelWireGuardControl::new(1420, InMemoryNetlinkTransport::new())
                .map_err(|e| CliError::Usage(e.to_string()))?;
            let diff = admit(&ctrl, interface, local_node, &canon).map_err(map_mesh_err)?;
            Ok(json!({
                "interface": interface,
                "local_node": local_node,
                "added": diff.added.len(),
                "updated": diff.updated.len(),
                "removed": diff.removed.len(),
            }))
        }
        MeshCommand::Revoke {
            interface,
            local_node,
            target_node,
            peers,
        } => {
            let canon = MeshCanon::new(peers.clone(), Vec::new());
            let ctrl = KernelWireGuardControl::new(1420, InMemoryNetlinkTransport::new())
                .map_err(|e| CliError::Usage(e.to_string()))?;
            let (updated, diff) =
                revoke(&ctrl, interface, local_node, &canon, target_node).map_err(map_mesh_err)?;
            Ok(json!({
                "interface": interface,
                "local_node": local_node,
                "revoked_node": target_node,
                "active_nodes": updated.nodes().iter().filter(|n| !n.revoked).count(),
                "added": diff.added.len(),
                "updated": diff.updated.len(),
                "removed": diff.removed.len(),
            }))
        }
        MeshCommand::Ipv4Bridge {
            action,
            project_id,
            zone,
            instance_name,
            network_interface,
            access_config_name,
            ttl_secs,
        } => {
            validate_gcp_project_id(project_id).map_err(|e| CliError::Usage(e.to_string()))?;
            validate_gcp_resource_name("zone", zone).map_err(|e| CliError::Usage(e.to_string()))?;
            validate_gcp_resource_name("instance_name", instance_name)
                .map_err(|e| CliError::Usage(e.to_string()))?;
            validate_gcp_resource_name("network_interface", network_interface)
                .map_err(|e| CliError::Usage(e.to_string()))?;

            let now = current_clock_stamp(0);
            let next_state = match action.as_str() {
                "attach" => {
                    let expires = ClockStamp {
                        boottime_ns: now
                            .boottime_ns
                            .saturating_add(ttl_secs.saturating_mul(1_000_000_000)),
                        boot_id_hash: now.boot_id_hash,
                        wall_epoch_secs: now.wall_epoch_secs.saturating_add(*ttl_secs),
                    };
                    let budget = BudgetSnapshot {
                        fixed_overhead_uusd: 0,
                        month_spot_spent_uusd: 0,
                        month_reserved_uusd: 0,
                        today_spent_uusd: 0,
                        today_reserved_uusd: 0,
                        suspect_unreaped_count: 0,
                        active_lease_count: 0,
                    };
                    step_ipv4_bridge(
                        &Ipv4BridgeState::Off,
                        Ipv4BridgeInput::Activate {
                            now,
                            expires,
                            budget,
                            worst_case_uusd: 0,
                            day_of_month: 1,
                        },
                    )
                    .map_err(|e: Ipv4BridgeError| CliError::Usage(format!("{e:?}")))?
                }
                "detach" => step_ipv4_bridge(&Ipv4BridgeState::Off, Ipv4BridgeInput::Deactivate)
                    .map_err(|e: Ipv4BridgeError| CliError::Usage(format!("{e:?}")))?,
                _ => Ipv4BridgeState::Off,
            };
            let (state_label, expires_boottime_ns, reserved_micro_usd) = match next_state {
                Ipv4BridgeState::Off => ("off", None, 0),
                Ipv4BridgeState::Active {
                    expires,
                    reserved_micro_usd,
                } => ("active", Some(expires.boottime_ns), reserved_micro_usd),
            };
            Ok(json!({
                "action": action,
                "state": state_label,
                "project_id": project_id,
                "zone": zone,
                "instance_name": instance_name,
                "network_interface": network_interface,
                "access_config_name": access_config_name,
                "expires_boottime_ns": expires_boottime_ns,
                "reserved_micro_usd": reserved_micro_usd,
            }))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(items: &[&str]) -> Vec<String> {
        items.iter().map(|x| (*x).to_owned()).collect()
    }

    #[test]
    fn mesh_enroll_admit_revoke_and_ipv4_bridge_execute() {
        let hex1 = "11".repeat(32);
        let hex2 = "22".repeat(32);

        let cmd = parse_mesh_args(&s(&[
            "enroll",
            "--node",
            "edge-node-01",
            "--site-id",
            "2",
            "--role",
            "edge",
            "--pubkey-hex",
            &hex2,
        ]))
        .expect("parse enroll");
        let out = execute_mesh(&cmd).expect("exec enroll");
        assert_eq!(out["node_id"], "edge-node-01");
        assert!(
            out["ula_ipv6"]
                .as_str()
                .expect("ip")
                .starts_with("fd4e:6f6d:6f73:")
        );

        let peer1 = format!("hub-gcp:1:hub:{hex1}:[2001:db8::1]:51820");
        let peer2 = format!("edge-node-01:2:edge:{hex2}");
        let admit_cmd = parse_mesh_args(&s(&[
            "admit",
            "--local-node",
            "hub-gcp",
            "--peer",
            &peer1,
            "--peer",
            &peer2,
        ]))
        .expect("parse admit");
        let admit_out = execute_mesh(&admit_cmd).expect("exec admit");
        assert_eq!(admit_out["added"], 1);

        let revoke_cmd = parse_mesh_args(&s(&[
            "revoke",
            "--local-node",
            "hub-gcp",
            "--target",
            "edge-node-01",
            "--peer",
            &peer1,
            "--peer",
            &peer2,
        ]))
        .expect("parse revoke");
        let revoke_out = execute_mesh(&revoke_cmd).expect("exec revoke");
        assert_eq!(revoke_out["active_nodes"], 1);

        let bridge_cmd = parse_mesh_args(&s(&[
            "ipv4-bridge",
            "--action",
            "attach",
            "--project",
            "nomos-dev",
            "--zone",
            "us-central1-a",
            "--instance",
            "hub-gcp",
        ]))
        .expect("parse ipv4-bridge");
        let bridge_out = execute_mesh(&bridge_cmd).expect("exec ipv4-bridge");
        assert_eq!(bridge_out["state"], "active");
    }
}
