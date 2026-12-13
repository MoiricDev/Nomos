//! Experiment E4: 4-node deterministic hub-and-spoke mesh convergence lab.

use nomos_core::mesh::address::{MESH_ULA_CIDR, derive_node_ipv6, format_ipv6, format_ula_cidr};
use nomos_core::mesh::policy::WG_INTERFACE_NAME;
use nomos_core::mesh::topology::{FlowProtocol, MeshCanon, MeshFlow, MeshNodeSpec, MeshRole};
use nomos_core::resource::Digest;
use nomos_mesh::{MIN_IPV6_PMTU, MeshControlPlane, MeshError};
use nomos_mesh_wireguard::{InMemoryNetlinkTransport, KernelWireGuardControl};

fn test_digest(seed: u8) -> Digest {
    Digest::from_bytes([seed; 32])
}

fn build_canon(hub_seed: u8, hub_endpoint: &str, spot_revoked: bool) -> MeshCanon {
    let nodes = vec![
        MeshNodeSpec {
            node_id: "hub-gcp".into(),
            site_id: 1,
            pubkey_digest: test_digest(hub_seed),
            role: MeshRole::Hub,
            endpoint: Some(hub_endpoint.into()),
            revoked: false,
        },
        MeshNodeSpec {
            node_id: "edge-node-01".into(),
            site_id: 2,
            pubkey_digest: test_digest(0x22),
            role: MeshRole::Edge,
            endpoint: None,
            revoked: false,
        },
        MeshNodeSpec {
            node_id: "gpu-01".into(),
            site_id: 3,
            pubkey_digest: test_digest(0x33),
            role: MeshRole::Edge,
            endpoint: None,
            revoked: false,
        },
        MeshNodeSpec {
            node_id: "spot-worker-1".into(),
            site_id: 4,
            pubkey_digest: test_digest(0x44),
            role: MeshRole::Ephemeral,
            endpoint: None,
            revoked: spot_revoked,
        },
    ];

    let flows = vec![
        MeshFlow {
            protocol: FlowProtocol::Tcp,
            port: 7443,
            source_role: Some(MeshRole::Edge),
        },
        MeshFlow {
            protocol: FlowProtocol::Udp,
            port: 51820,
            source_role: None,
        },
    ];

    MeshCanon::new(nodes, flows)
}

#[test]
fn experiment_e4_four_node_convergence_revocation_and_failover() {
    let canon = build_canon(0x11, "[2001:db8:1::1]:51820", false);

    let hub = KernelWireGuardControl::new(1420, InMemoryNetlinkTransport::new())
        .expect("valid PMTU 1420");
    let fedora = KernelWireGuardControl::new(1420, InMemoryNetlinkTransport::new())
        .expect("valid PMTU 1420");
    let g15 = KernelWireGuardControl::new(1420, InMemoryNetlinkTransport::new())
        .expect("valid PMTU 1420");
    let spot = KernelWireGuardControl::new(1420, InMemoryNetlinkTransport::new())
        .expect("valid PMTU 1420");

    // 1. Initial convergence across all 4 nodes.
    let hub_diff = hub
        .apply_peer_set(WG_INTERFACE_NAME, "hub-gcp", &canon)
        .expect("hub convergence");
    assert_eq!(hub_diff.added.len(), 3);
    assert!(hub_diff.updated.is_empty());
    assert!(hub_diff.removed.is_empty());

    for peer in &hub_diff.added {
        assert_eq!(peer.allowed_ips.len(), 1);
        assert!(peer.allowed_ips[0].starts_with("fd4e:6f6d:6f73:"));
        assert!(peer.allowed_ips[0].ends_with("/128"));
    }

    for (node_id, ctrl) in [
        ("edge-node-01", &fedora),
        ("gpu-01", &g15),
        ("spot-worker-1", &spot),
    ] {
        let diff = ctrl
            .apply_peer_set(WG_INTERFACE_NAME, node_id, &canon)
            .expect("spoke convergence");
        assert_eq!(diff.added.len(), 1);
        assert_eq!(diff.added[0].node_id, "hub-gcp");
        assert_eq!(diff.added[0].allowed_ips, vec![MESH_ULA_CIDR.to_owned()]);
        assert_eq!(diff.added[0].persistent_keepalive_secs, Some(25));
    }

    hub.apply_hosts_block(&canon).expect("hosts block");
    hub.apply_nftables("hub-gcp", &canon).expect("nftables");

    let hosts = hub.transport().hosts_block().expect("read hosts");
    assert!(hosts.contains("hub-gcp.nomos.internal"));
    assert!(hosts.contains("edge-node-01.nomos.internal"));
    assert!(hosts.contains("gpu-01.nomos.internal"));
    assert!(hosts.contains("spot-worker-1.nomos.internal"));

    let nft = hub.transport().nftables_policy().expect("read nftables");
    assert!(nft.contains("table inet nomos_mesh"));
    assert!(nft.contains("iifname != \"wg-nomos\" return"));
    assert!(nft.contains("drop"));

    // 2. Re-applying identical Canon is a strict no-op.
    let noop_hub = hub
        .apply_peer_set(WG_INTERFACE_NAME, "hub-gcp", &canon)
        .expect("hub noop");
    assert!(noop_hub.is_empty());

    let noop_fedora = fedora
        .apply_peer_set(WG_INTERFACE_NAME, "edge-node-01", &canon)
        .expect("fedora noop");
    assert!(noop_fedora.is_empty());

    assert_eq!(
        hub.transport().applied_diffs().expect("diffs").len(),
        1,
        "no-op apply must not emit a transport diff"
    );

    // 3. Revoking spot-worker-1 removes it from hub-gcp and drops it from hosts/nftables.
    let revoked_canon = build_canon(0x11, "[2001:db8:1::1]:51820", true);
    let revoke_diff = hub
        .apply_peer_set(WG_INTERFACE_NAME, "hub-gcp", &revoked_canon)
        .expect("hub revoke");
    assert!(revoke_diff.added.is_empty());
    assert!(revoke_diff.updated.is_empty());
    assert_eq!(revoke_diff.removed.len(), 1);
    assert_eq!(revoke_diff.removed[0].node_id, "spot-worker-1");

    let remaining = hub
        .observe_peers(WG_INTERFACE_NAME)
        .expect("observe after revoke");
    assert_eq!(remaining.len(), 2);
    assert!(remaining.iter().all(|p| p.node_id != "spot-worker-1"));

    hub.apply_hosts_block(&revoked_canon)
        .expect("hosts after revoke");
    hub.apply_nftables("hub-gcp", &revoked_canon)
        .expect("nftables after revoke");

    let hosts_after = hub.transport().hosts_block().expect("read hosts");
    assert!(!hosts_after.contains("spot-worker-1.nomos.internal"));

    let spot_ula = format_ipv6(derive_node_ipv6(4, test_digest(0x44)));
    let nft_after = hub.transport().nftables_policy().expect("read nftables");
    assert!(!nft_after.contains(&spot_ula));

    // 4. Hub failover / re-key updates endpoints and keys deterministically across all edges.
    let failover_canon = build_canon(0x99, "[2001:db8:2::99]:51820", true);
    for (node_id, ctrl) in [("edge-node-01", &fedora), ("gpu-01", &g15)] {
        let diff = ctrl
            .apply_peer_set(WG_INTERFACE_NAME, node_id, &failover_canon)
            .expect("edge failover");
        assert!(diff.added.is_empty());
        assert!(diff.removed.is_empty());
        assert_eq!(diff.updated.len(), 1);
        assert_eq!(diff.updated[0].node_id, "hub-gcp");
        assert_eq!(diff.updated[0].pubkey_digest, test_digest(0x99));
        assert_eq!(
            diff.updated[0].endpoint.as_deref(),
            Some("[2001:db8:2::99]:51820")
        );

        let observed = ctrl
            .observe_peers(WG_INTERFACE_NAME)
            .expect("observe failover");
        assert_eq!(observed.len(), 1);
        assert_eq!(observed[0].pubkey_digest, test_digest(0x99));
        assert_eq!(
            observed[0].endpoint.as_deref(),
            Some("[2001:db8:2::99]:51820")
        );
    }
}

#[test]
fn mtu_below_ipv6_minimum_is_rejected_fail_closed() {
    let err = KernelWireGuardControl::new(MIN_IPV6_PMTU - 1, InMemoryNetlinkTransport::new())
        .expect_err("PMTU < 1280 must fail closed");
    assert!(matches!(err, MeshError::InvalidConfig(_)));
}

#[test]
fn kernel_wireguard_converges_under_custom_ula_prefix() {
    let custom_prefix = [0xfd, 0xaa, 0xbb, 0xcc, 0xdd, 0xee];
    let nodes = vec![
        MeshNodeSpec {
            node_id: "hub-custom".into(),
            site_id: 1,
            pubkey_digest: test_digest(0x11),
            role: MeshRole::Hub,
            endpoint: Some("[2001:db8:99::1]:51820".into()),
            revoked: false,
        },
        MeshNodeSpec {
            node_id: "edge-custom".into(),
            site_id: 2,
            pubkey_digest: test_digest(0x22),
            role: MeshRole::Edge,
            endpoint: None,
            revoked: false,
        },
    ];
    let canon = MeshCanon::with_ula_prefix(
        nodes,
        vec![MeshFlow {
            protocol: FlowProtocol::Udp,
            port: 7443,
            source_role: None,
        }],
        custom_prefix,
    )
    .expect("custom ULA canon");

    let ctrl = KernelWireGuardControl::new(1420, InMemoryNetlinkTransport::new()).expect("control");
    let diff = ctrl
        .apply_peer_set(WG_INTERFACE_NAME, "edge-custom", &canon)
        .expect("converge custom ULA prefix");
    assert_eq!(diff.added.len(), 1);
    assert_eq!(
        diff.added[0].allowed_ips,
        vec![format_ula_cidr(custom_prefix)]
    );

    ctrl.apply_nftables("edge-custom", &canon)
        .expect("nftables custom prefix");
    let nft = ctrl.transport().nftables_policy().expect("read nftables");
    assert!(nft.contains("fdaa:bbcc:ddee::/48"));
}
