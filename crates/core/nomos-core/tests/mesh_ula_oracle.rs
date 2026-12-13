//! Verification oracle for `nomos-core::mesh` (ADR 0029, Slice 15).
//!
//! Covers:
//! - Deterministic RFC 4193 ULA derivation inside `fd4e:6f6d:6f73::/48` and
//!   RFC 5952 formatting verified against `std::net::Ipv6Addr`
//! - Compile-time rejection of synthetic IID collisions
//! - Hub-and-spoke peer-set symmetry and revocation exclusion
//! - Deterministic `nftables` and `/etc/hosts` rendering across insertion orders
//! - `Ipv4BridgeState` expiration on `CLOCK_BOOTTIME` suspend and `boot_id_hash` reboot

use std::net::Ipv6Addr;

use nomos_core::mesh::MeshDomainError;
use nomos_core::mesh::address::{
    MESH_ULA_CIDR, MESH_ULA_PREFIX, compile_addresses, derive_node_ipv6, derive_node_ipv6_in,
    format_ipv6, format_ula_cidr,
};
use nomos_core::mesh::policy::{render_hosts_block, render_nftables_input};
use nomos_core::mesh::topology::{
    EDGE_KEEPALIVE_SECS, FlowProtocol, Ipv4BridgeError, Ipv4BridgeInput, Ipv4BridgeState,
    MeshCanon, MeshFlow, MeshNodeSpec, MeshRole, compile_peer_set, step_ipv4_bridge,
};
use nomos_core::offload::budget::{BudgetRejectReason, BudgetSnapshot, DEFAULT_FIXED_OVERHEAD};
use nomos_core::resource::Digest;
use nomos_core::time::ClockStamp;
use proptest::prelude::*;

fn digest_with_byte(b: u8) -> Digest {
    Digest::from_bytes([b; 32])
}

fn node(
    node_id: &str,
    site_id: u16,
    pubkey_digest: Digest,
    role: MeshRole,
    endpoint: Option<&str>,
    revoked: bool,
) -> MeshNodeSpec {
    MeshNodeSpec {
        node_id: String::from(node_id),
        site_id,
        pubkey_digest,
        role,
        endpoint: endpoint.map(String::from),
        revoked,
    }
}

fn stamp(boot: u8, boottime_ns: u64, wall_epoch_secs: u64) -> ClockStamp {
    ClockStamp {
        boot_id_hash: digest_with_byte(boot),
        boottime_ns,
        wall_epoch_secs,
    }
}

fn clean_budget() -> BudgetSnapshot {
    BudgetSnapshot {
        fixed_overhead_uusd: DEFAULT_FIXED_OVERHEAD,
        month_spot_spent_uusd: 0,
        month_reserved_uusd: 0,
        today_spent_uusd: 0,
        today_reserved_uusd: 0,
        suspect_unreaped_count: 0,
        active_lease_count: 0,
    }
}

proptest! {
    #[test]
    fn prop_ula_derivation_and_rfc5952_formatting_match_std_ipv6(
        site_id in any::<u16>(),
        digest_bytes in any::<[u8; 32]>(),
    ) {
        let digest = Digest::from_bytes(digest_bytes);
        let addr = derive_node_ipv6(site_id, digest);

        prop_assert_eq!(&addr[0..6], &MESH_ULA_PREFIX);
        prop_assert_eq!(&addr[6..8], &site_id.to_be_bytes());
        prop_assert_eq!(&addr[8..16], &digest_bytes[0..8]);

        let expected = Ipv6Addr::from(addr).to_string();
        prop_assert_eq!(format_ipv6(addr), expected);
    }
}

#[test]
fn format_ipv6_handles_zero_compression_edge_cases() {
    let cases = [
        [0u8; 16],
        [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1],
        [
            0xfd, 0x4e, 0x6f, 0x6d, 0x6f, 0x73, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        ],
        [
            0xfd, 0x4e, 0x6f, 0x6d, 0x6f, 0x73, 0, 1, 0, 0, 0, 0, 0, 0, 0, 1,
        ],
        [
            0xfd, 0x4e, 0x6f, 0x6d, 0x6f, 0x73, 0, 1, 0, 1, 0, 2, 0, 3, 0, 4,
        ],
        // Tie-breaking: leftmost zero run of equal length wins.
        [0xfd, 0x4e, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 2, 0, 3],
    ];
    for bytes in cases {
        assert_eq!(format_ipv6(bytes), Ipv6Addr::from(bytes).to_string());
    }
}

#[test]
fn compile_addresses_rejects_synthetic_iid_collision() {
    let mut d1 = [0x11u8; 32];
    let mut d2 = [0x22u8; 32];
    // Same first 8 bytes -> same 64-bit IID even though full 32-byte digests differ.
    d1[0..8].copy_from_slice(&[0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff, 0x00, 0x01]);
    d2[0..8].copy_from_slice(&[0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff, 0x00, 0x01]);

    let canon = MeshCanon::new(
        vec![
            node(
                "node-b",
                7,
                Digest::from_bytes(d2),
                MeshRole::Edge,
                None,
                false,
            ),
            node(
                "node-a",
                7,
                Digest::from_bytes(d1),
                MeshRole::Edge,
                None,
                false,
            ),
        ],
        vec![],
    );

    let err = compile_addresses(&canon).unwrap_err();
    assert_eq!(
        err,
        MeshDomainError::AddressCollision {
            first_node_id: String::from("node-a"),
            second_node_id: String::from("node-b"),
            ipv6: derive_node_ipv6(7, Digest::from_bytes(d1)),
        }
    );
    assert!(matches!(
        compile_peer_set(&canon, "node-a"),
        Err(MeshDomainError::AddressCollision { .. })
    ));
}

#[test]
fn peer_set_symmetry_and_revocation_exclusion() {
    let hub = node(
        "hub-gcp",
        0,
        digest_with_byte(0x01),
        MeshRole::Hub,
        Some("34.120.0.10:51820"),
        false,
    );
    let edge = node(
        "cell-01",
        1,
        digest_with_byte(0x02),
        MeshRole::Edge,
        None,
        false,
    );
    let eph = node(
        "spot-01",
        2,
        digest_with_byte(0x03),
        MeshRole::Ephemeral,
        None,
        false,
    );
    let revoked_edge = node(
        "cell-revoked",
        3,
        digest_with_byte(0x04),
        MeshRole::Edge,
        None,
        true,
    );

    let canon = MeshCanon::new(
        vec![eph.clone(), revoked_edge, edge.clone(), hub.clone()],
        vec![],
    );

    // Hub peers with every non-revoked node using /128 AllowedIPs and no keepalive.
    let hub_peers = compile_peer_set(&canon, "hub-gcp").unwrap();
    assert_eq!(hub_peers.len(), 2);
    assert_eq!(hub_peers[0].node_id, "cell-01");
    assert_eq!(
        hub_peers[0].allowed_ips,
        vec![format!(
            "{}/128",
            format_ipv6(derive_node_ipv6(edge.site_id, edge.pubkey_digest))
        )]
    );
    assert_eq!(hub_peers[0].persistent_keepalive_secs, None);
    assert_eq!(hub_peers[1].node_id, "spot-01");
    assert_eq!(
        hub_peers[1].allowed_ips,
        vec![format!(
            "{}/128",
            format_ipv6(derive_node_ipv6(eph.site_id, eph.pubkey_digest))
        )]
    );
    assert_eq!(hub_peers[1].persistent_keepalive_secs, None);

    // Edge and Ephemeral peer only with Hub using fd4e:6f6d:6f73::/48 and keepalive=25.
    for local_id in ["cell-01", "spot-01"] {
        let peers = compile_peer_set(&canon, local_id).unwrap();
        assert_eq!(peers.len(), 1);
        assert_eq!(peers[0].node_id, "hub-gcp");
        assert_eq!(peers[0].allowed_ips, vec![String::from(MESH_ULA_CIDR)]);
        assert_eq!(
            peers[0].persistent_keepalive_secs,
            Some(EDGE_KEEPALIVE_SECS)
        );
        assert_eq!(EDGE_KEEPALIVE_SECS, 25);
        assert_eq!(peers[0].endpoint.as_deref(), Some("34.120.0.10:51820"));
    }

    // Revoked node gets an empty peer set and is absent from all other peer sets.
    assert!(compile_peer_set(&canon, "cell-revoked").unwrap().is_empty());
}

#[test]
fn policy_and_hosts_rendering_are_insertion_order_independent() {
    let hub = node(
        "hub-gcp",
        0,
        digest_with_byte(0x01),
        MeshRole::Hub,
        Some("34.120.0.10:51820"),
        false,
    );
    let edge_a = node(
        "cell-alpha",
        1,
        digest_with_byte(0x02),
        MeshRole::Edge,
        None,
        false,
    );
    let edge_b = node(
        "cell-beta",
        1,
        digest_with_byte(0x03),
        MeshRole::Edge,
        None,
        false,
    );
    let revoked = node(
        "cell-dead",
        1,
        digest_with_byte(0x04),
        MeshRole::Edge,
        None,
        true,
    );

    let flow_quic = MeshFlow {
        protocol: FlowProtocol::Udp,
        port: 4433,
        source_role: None,
    };
    let flow_metrics = MeshFlow {
        protocol: FlowProtocol::Tcp,
        port: 9100,
        source_role: Some(MeshRole::Hub),
    };

    let canon_a = MeshCanon::new(
        vec![hub.clone(), edge_a.clone(), edge_b.clone(), revoked.clone()],
        vec![flow_quic, flow_metrics],
    );
    let canon_b = MeshCanon::new(
        vec![revoked, edge_b, hub, edge_a],
        vec![flow_metrics, flow_quic, flow_metrics],
    );

    assert_eq!(render_hosts_block(&canon_a), render_hosts_block(&canon_b));
    assert_eq!(
        render_nftables_input(&canon_a, "cell-alpha"),
        render_nftables_input(&canon_b, "cell-alpha")
    );

    let hosts = render_hosts_block(&canon_a);
    assert!(hosts.contains("cell-alpha.nomos.internal"));
    assert!(hosts.contains("cell-beta.nomos.internal"));
    assert!(hosts.contains("hub-gcp.nomos.internal"));
    assert!(!hosts.contains("cell-dead.nomos.internal"));

    let nft = render_nftables_input(&canon_a, "cell-alpha");
    assert!(nft.contains("iifname != \"wg-nomos\" return"));
    assert!(nft.contains("ip6 saddr fd4e:6f6d:6f73::/48 udp dport 4433 accept"));
    assert!(nft.contains("tcp dport 9100 accept"));
    assert!(nft.contains("    drop\n"));
}

#[test]
fn ipv4_bridge_expires_on_boottime_suspend_and_boot_id_reboot() {
    let t0 = stamp(1, 100_000_000_000, 1_700_000_100);
    let expires = stamp(1, 400_000_000_000, 1_700_000_400);

    // Budget gate rejects when SuspectUnreaped > 0.
    let mut blocked_budget = clean_budget();
    blocked_budget.suspect_unreaped_count = 1;
    let err = step_ipv4_bridge(
        &Ipv4BridgeState::Off,
        Ipv4BridgeInput::Activate {
            now: t0,
            expires,
            budget: blocked_budget,
            worst_case_uusd: 50_000,
            day_of_month: 12,
        },
    )
    .unwrap_err();
    assert_eq!(
        err,
        Ipv4BridgeError::BudgetRejected(BudgetRejectReason::SuspectUnreaped)
    );

    // Clean budget admits activation.
    let active = step_ipv4_bridge(
        &Ipv4BridgeState::Off,
        Ipv4BridgeInput::Activate {
            now: t0,
            expires,
            budget: clean_budget(),
            worst_case_uusd: 50_000,
            day_of_month: 12,
        },
    )
    .unwrap();
    assert_eq!(
        active,
        Ipv4BridgeState::Active {
            expires,
            reserved_micro_usd: 50_000,
        }
    );

    // Mid-lease tick keeps bridge Active.
    let mid = stamp(1, 250_000_000_000, 1_700_000_250);
    assert_eq!(
        step_ipv4_bridge(&active, Ipv4BridgeInput::Tick { now: mid }).unwrap(),
        active
    );

    // Lid-closed suspend advances CLOCK_BOOTTIME past expires -> Off.
    let after_suspend = stamp(1, 400_000_000_001, 1_700_000_401);
    assert_eq!(
        step_ipv4_bridge(&active, Ipv4BridgeInput::Tick { now: after_suspend }).unwrap(),
        Ipv4BridgeState::Off
    );

    // Reboot changes boot_id_hash even if boottime_ns and wall_epoch_secs are smaller -> Off.
    let after_reboot = stamp(2, 5_000_000_000, 1_700_000_120);
    assert_eq!(
        step_ipv4_bridge(&active, Ipv4BridgeInput::Tick { now: after_reboot }).unwrap(),
        Ipv4BridgeState::Off
    );
}

#[test]
fn custom_ula_prefix_is_compiled_and_non_fd_prefix_rejected() {
    let custom_prefix = [0xfd, 0x12, 0x34, 0x56, 0x78, 0x9a];
    let nodes = vec![
        node(
            "hub",
            1,
            digest_with_byte(0x11),
            MeshRole::Hub,
            Some("[2001:db8::1]:51820"),
            false,
        ),
        node(
            "edge",
            2,
            digest_with_byte(0x22),
            MeshRole::Edge,
            None,
            false,
        ),
    ];
    let flows = vec![MeshFlow {
        protocol: FlowProtocol::Udp,
        port: 7443,
        source_role: None,
    }];
    let canon = MeshCanon::with_ula_prefix(nodes.clone(), flows.clone(), custom_prefix)
        .expect("0xfd prefix accepted");

    let expected_cidr = format_ula_cidr(custom_prefix);
    assert_eq!(expected_cidr, "fd12:3456:789a::/48");
    assert_eq!(canon.ula_prefix(), custom_prefix);

    let addrs = compile_addresses(&canon).expect("compile custom addresses");
    assert_eq!(
        addrs[0].ipv6,
        derive_node_ipv6_in(custom_prefix, 2, digest_with_byte(0x22))
    );

    let edge_peers = compile_peer_set(&canon, "edge").expect("edge peers");
    assert_eq!(edge_peers.len(), 1);
    assert_eq!(edge_peers[0].allowed_ips, vec![expected_cidr.clone()]);

    let nft = render_nftables_input(&canon, "hub");
    assert!(nft.contains(&format!("ip6 saddr {expected_cidr} udp dport 7443 accept")));

    let non_ula = [0x20, 0x01, 0x0d, 0xb8, 0x00, 0x00];
    let err = MeshCanon::with_ula_prefix(nodes, flows, non_ula).unwrap_err();
    assert_eq!(err, MeshDomainError::InvalidUlaPrefix(non_ula));
}
