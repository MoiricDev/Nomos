//! Bidirectional bridge between live `ClusterSnapshot` models and strongly typed `iso_diagram::Diagram`.

use crate::snapshot::{
    ClusterSnapshot, LogEntry, TargetGroup, TargetSnapshot, TargetStatus, format_cents,
};
use crate::tokens::ThemeMode;
use iso_diagram::builder::DiagramBuilder;
use iso_diagram::model::{
    Asset, Diagram, EdgeStyle, NodeId, NodeStatus, ThemePreset, Tint, ZoneStyle,
};
use std::collections::HashMap;

/// Active topology viewport projection (both driven by Jacquard's `iso-diagram`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GraphProjection {
    #[default]
    Isometric,
    Ortho2D,
}

impl GraphProjection {
    pub fn label(self) -> &'static str {
        match self {
            Self::Isometric => "Iso",
            Self::Ortho2D => "2D",
        }
    }

    pub fn toggle(self) -> Self {
        match self {
            Self::Isometric => Self::Ortho2D,
            Self::Ortho2D => Self::Isometric,
        }
    }
}

/// Compiles a live or simulated `ClusterSnapshot` into an interactive `iso_diagram::Diagram`.
pub fn snapshot_to_diagram(
    targets: &[TargetSnapshot],
    title: &str,
    theme_mode: ThemeMode,
) -> Diagram {
    let mut b = DiagramBuilder::new(title);
    b.theme(match theme_mode {
        ThemeMode::WarmPaper => ThemePreset::WarmPaper,
        ThemeMode::ObsidianSlate => ThemePreset::ObsidianSlate,
    });

    let group_defs = [
        (
            TargetGroup::Apis,
            "gcp_apis",
            "Control & GCP APIs",
            ZoneStyle::Wireframe,
            Tint::Cobalt,
        ),
        (
            TargetGroup::Iam,
            "iam_identity",
            "IAM & Principals",
            ZoneStyle::Dashed,
            Tint::Plum,
        ),
        (
            TargetGroup::Network,
            "vpc_ipv6",
            "VPC & IPv6 Ingress",
            ZoneStyle::Solid,
            Tint::Cobalt,
        ),
        (
            TargetGroup::Storage,
            "storage",
            "Block & Drive Vaults",
            ZoneStyle::Solid,
            Tint::Sage,
        ),
        (
            TargetGroup::Compute,
            "compute",
            "Compute Instances",
            ZoneStyle::Solid,
            Tint::Amber,
        ),
        (
            TargetGroup::WireGuard,
            "wireguard",
            "WireGuard Mesh",
            ZoneStyle::Dashed,
            Tint::Pine,
        ),
    ];

    let mut zone_ids = HashMap::new();
    for &(grp, slug, label, style, tint) in &group_defs {
        if targets.iter().any(|t| t.group == grp) {
            let zid = b.add_zone(slug, label, style, tint, None);
            zone_ids.insert(grp, zid);
        }
    }
    let obs_zone = if targets.iter().any(|t| t.urn.contains("node-observability")) {
        Some(b.add_zone(
            "observability_plane",
            "FabricO11y Server",
            ZoneStyle::Solid,
            Tint::Pine,
            None,
        ))
    } else {
        None
    };

    let mut node_by_urn: HashMap<String, NodeId> = HashMap::with_capacity(targets.len());
    for t in targets {
        let zid = if matches!(
            t.urn.as_str(),
            "gcp.vm/node-observability" | "gcp.disk/disk-node-observability-30g"
        ) {
            obs_zone.or_else(|| zone_ids.get(&t.group).copied())
        } else {
            zone_ids.get(&t.group).copied()
        };
        let asset = asset_for_target(t);
        let sub = subtitle_for_target(t);
        let status = match t.status {
            TargetStatus::Converged => NodeStatus::Healthy,
            TargetStatus::InFlight => NodeStatus::Active,
            TargetStatus::Drifted => NodeStatus::Degraded,
            TargetStatus::Poisoned => NodeStatus::Failed,
            TargetStatus::Planned => NodeStatus::Pending,
        };
        let mut nr = b.insert_node(&t.urn, asset, &t.display_name, zid);
        if !sub.is_empty() {
            nr = nr.subtitle(sub);
        }
        let nid = nr.tint(tint_for_target(t)).status(status).id();
        node_by_urn.insert(t.urn.clone(), nid);
    }

    for t in targets {
        let Some(&from_id) = node_by_urn.get(&t.urn) else {
            continue;
        };
        for down in &t.downstream {
            let Some(&to_id) = node_by_urn.get(down) else {
                continue;
            };
            let is_wg = t.group == TargetGroup::WireGuard || down.starts_with("wg.peer/");
            let is_iam = t.group == TargetGroup::Iam || t.group == TargetGroup::Apis;
            let style = if is_wg {
                EdgeStyle::Dashed
            } else if is_iam {
                EdgeStyle::Dotted
            } else {
                EdgeStyle::Solid
            };
            let tint = if is_wg {
                Tint::Pine
            } else if is_iam {
                Tint::Plum
            } else {
                Tint::Cobalt
            };
            let mut er = b.edge(from_id, to_id).style(style).tint(tint);
            if is_wg {
                er = er.label("wg0");
            }
            let _ = er.id();
        }
    }

    b.build()
}

/// Converts any declarative `iso_diagram::Diagram` into a browsable `ClusterSnapshot`.
pub fn diagram_to_snapshot(diagram: &Diagram) -> ClusterSnapshot {
    let mut upstream_map: HashMap<usize, Vec<String>> = HashMap::new();
    let mut downstream_map: HashMap<usize, Vec<String>> = HashMap::new();
    for edge in &diagram.edges {
        let from_urn = diagram.node(edge.from).slug.clone();
        let to_urn = diagram.node(edge.to).slug.clone();
        downstream_map.entry(edge.from.0).or_default().push(to_urn);
        upstream_map.entry(edge.to.0).or_default().push(from_urn);
    }

    let targets = diagram
        .nodes
        .iter()
        .map(|n| {
            let group = group_for_asset(n.asset);
            let status = match n.status {
                NodeStatus::Healthy => TargetStatus::Converged,
                NodeStatus::Active => TargetStatus::InFlight,
                NodeStatus::Degraded => TargetStatus::Drifted,
                NodeStatus::Failed => TargetStatus::Poisoned,
                NodeStatus::Pending => TargetStatus::Planned,
            };
            let zone_title = n.zone.map_or("Campus", |z| diagram.zone(z).title.as_str());
            TargetSnapshot {
                urn: n.slug.clone(),
                display_name: n.title.clone(),
                kind_label: n.asset.kind_name().to_owned(),
                group,
                status,
                generation: 1,
                spec_hash_short: format!("dsl:{:04x}", n.id.0 + 0x100),
                monthly_cents: 0,
                external_ipv6: matches!(n.asset, Asset::Cloud | Asset::Router),
                allow_llm_secrets: false,
                iam_roles: Vec::new(),
                endpoint: n.subtitle.clone(),
                description: format!("{} · Zone: {zone_title}", n.asset.kind_name()),
                last_apply_ms: None,
                drift_count: Some(0),
                latency_ms: None,
                upstream: upstream_map.remove(&n.id.0).unwrap_or_default(),
                downstream: downstream_map.remove(&n.id.0).unwrap_or_default(),
                manifest_json: format!(
                    "{{\n  \"slug\": {:?},\n  \"asset\": {:?},\n  \"zone\": {:?}\n}}",
                    n.slug,
                    n.asset.rust_expr(),
                    zone_title
                ),
                runbook_hint: None,
            }
        })
        .collect();

    ClusterSnapshot {
        project_id: diagram.title.clone(),
        source_label: format!("scene:{}", diagram.title),
        total_monthly_cents: 0,
        budget_limit_cents: 0,
        targets,
        logs: vec![LogEntry {
            timestamp: "0ms".into(),
            urn: diagram.title.clone(),
            level: "SCENE".into(),
            message: format!(
                "Compiled {} nodes, {} zones",
                diagram.nodes.len(),
                diagram.zones.len()
            ),
        }],
    }
}

fn asset_for_target(t: &TargetSnapshot) -> Asset {
    match t.kind_label.as_str() {
        "ComputeInstance" => Asset::Rack {
            blades: 3,
            pedestal: t.urn.contains("node-ctrl")
                || t.urn.contains("node-vcs")
                || t.urn.contains("node-observability"),
        },
        "BatchJobTemplate" => Asset::Pod,
        "PersistentDisk" => Asset::Drum { rings: 3 },
        "DriveBucketFolder" => Asset::Crate,
        "FirewallRule" => Asset::Firewall,
        "VpcNetwork" => Asset::Switch { ports: 8 },
        "Ipv6Subnet" | "StaticIpv6Address" => Asset::Router,
        "WireGuardPeer" => Asset::Lock,
        "ServiceAccount" => Asset::Chip,
        "EnabledApi" => Asset::Cloud,
        _ => Asset::Pod,
    }
}

fn group_for_asset(asset: Asset) -> TargetGroup {
    match asset {
        Asset::Rack { .. } | Asset::Pod => TargetGroup::Compute,
        Asset::Firewall | Asset::Switch { .. } | Asset::Router | Asset::Balancer => {
            TargetGroup::Network
        }
        Asset::Drum { .. } | Asset::Crate => TargetGroup::Storage,
        Asset::Lock => TargetGroup::WireGuard,
        Asset::Chip => TargetGroup::Iam,
        Asset::Cloud | Asset::Laptop => TargetGroup::Apis,
    }
}

fn tint_for_target(t: &TargetSnapshot) -> Tint {
    match t.status {
        TargetStatus::Drifted | TargetStatus::InFlight => return Tint::Amber,
        TargetStatus::Poisoned => return Tint::Crimson,
        _ => {}
    }
    if matches!(
        t.urn.as_str(),
        "gcp.vm/node-observability" | "gcp.disk/disk-node-observability-30g"
    ) {
        return Tint::Pine;
    }
    match t.group {
        TargetGroup::Compute => Tint::Amber,
        TargetGroup::Network => Tint::Cobalt,
        TargetGroup::Storage => Tint::Sage,
        TargetGroup::WireGuard => Tint::Pine,
        TargetGroup::Iam => Tint::Plum,
        TargetGroup::Apis | TargetGroup::All => Tint::Slate,
    }
}

fn subtitle_for_target(t: &TargetSnapshot) -> String {
    if t.monthly_cents > 0 {
        format_cents(t.monthly_cents)
    } else if let Some(ep) = &t.endpoint {
        ep.clone()
    } else {
        t.kind_label.clone()
    }
}
