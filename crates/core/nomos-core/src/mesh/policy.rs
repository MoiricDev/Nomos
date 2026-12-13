//! Deterministic `nftables` input policy and `/etc/hosts` block rendering.

use alloc::string::String;
use core::fmt::Write;

use crate::mesh::address::{MESH_ULA_CIDR, derive_node_ipv6, format_ipv6};
use crate::mesh::topology::MeshCanon;

/// Name of the Linux kernel WireGuard interface managed by Nomos.
pub const WG_INTERFACE_NAME: &str = "wg-nomos";

/// Renders a default-drop `nftables` input chain for `wg-nomos` allowing only
/// established/related return traffic, ICMPv6, and Canon-declared flows.
///
/// Complexity: $O(\lvert P \rvert + \lvert F \rvert)$ time and auxiliary space.
#[must_use]
pub fn render_nftables_input(canon: &MeshCanon, local_node_id: &str) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "# nomos-mesh nftables input policy for {local_node_id}"
    );
    out.push_str("table inet nomos_mesh {\n");
    out.push_str("  chain input {\n");
    out.push_str("    type filter hook input priority filter; policy accept;\n");
    let _ = writeln!(out, "    iifname != \"{WG_INTERFACE_NAME}\" return");
    out.push_str("    ct state established,related accept\n");
    out.push_str("    ip6 nexthdr icmpv6 accept\n");

    for flow in canon.flows() {
        let proto = flow.protocol.as_nft_str();
        match flow.source_role {
            None => {
                let _ = writeln!(
                    out,
                    "    ip6 saddr {MESH_ULA_CIDR} {proto} dport {} accept",
                    flow.port
                );
            }
            Some(role) => {
                for node in canon.nodes() {
                    if !node.revoked && node.role == role && node.node_id != local_node_id {
                        let ip = format_ipv6(derive_node_ipv6(node.site_id, node.pubkey_digest));
                        let _ = writeln!(
                            out,
                            "    ip6 saddr {ip}/128 {proto} dport {} accept",
                            flow.port
                        );
                    }
                }
            }
        }
    }

    out.push_str("    drop\n");
    out.push_str("  }\n");
    out.push_str("}\n");
    out
}

/// Renders the deterministic `/etc/hosts` block for all non-revoked nodes in `canon`.
///
/// Complexity: $O(\lvert P \rvert)$ time and auxiliary space.
#[must_use]
pub fn render_hosts_block(canon: &MeshCanon) -> String {
    let mut out = String::from("# BEGIN NOMOS MESH\n");
    for node in canon.nodes() {
        if node.revoked {
            continue;
        }
        let ip = format_ipv6(derive_node_ipv6(node.site_id, node.pubkey_digest));
        let _ = writeln!(out, "{ip} {}.nomos.internal", node.node_id);
    }
    out.push_str("# END NOMOS MESH\n");
    out
}
