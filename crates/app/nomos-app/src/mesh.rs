//! Application use cases for kernel-WireGuard mesh enrollment, admission, revocation,
//! and leased on-demand IPv4 bridge control.

use core::fmt;

use nomos_cloud::{CloudError, CloudOperation, CloudSubstrate};
use nomos_core::mesh::MeshDomainError;
use nomos_core::mesh::address::compile_addresses;
use nomos_core::mesh::topology::{
    Ipv4BridgeError, Ipv4BridgeInput, Ipv4BridgeState, MeshCanon, MeshFlow, MeshNodeSpec,
    step_ipv4_bridge,
};
use nomos_core::offload::budget::BudgetSnapshot;
use nomos_core::time::ClockStamp;
use nomos_mesh::{MeshControlPlane, MeshError, PeerDiff};

/// Errors returned by [`crate::mesh`] use cases.
#[derive(Debug)]
pub enum MeshAppError {
    /// Mesh domain compilation or address-collision error.
    Domain(MeshDomainError),
    /// Mesh control-plane port/adapter error.
    Mesh(MeshError),
    /// Cloud substrate port/adapter error.
    Cloud(CloudError),
    /// Leased IPv4 bridge state-machine error.
    Bridge(Ipv4BridgeError),
    /// Requested target node is not present in `MeshCanon`.
    UnknownNode(String),
}

impl fmt::Display for MeshAppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Domain(err) => write!(f, "mesh domain error: {err}"),
            Self::Mesh(err) => write!(f, "mesh control error: {err}"),
            Self::Cloud(err) => write!(f, "cloud bridge error: {err}"),
            Self::Bridge(err) => write!(f, "ipv4 bridge error: {err:?}"),
            Self::UnknownNode(id) => write!(f, "unknown mesh node `{id}`"),
        }
    }
}

impl std::error::Error for MeshAppError {}

impl From<MeshDomainError> for MeshAppError {
    fn from(err: MeshDomainError) -> Self {
        Self::Domain(err)
    }
}

impl From<MeshError> for MeshAppError {
    fn from(err: MeshError) -> Self {
        Self::Mesh(err)
    }
}

impl From<CloudError> for MeshAppError {
    fn from(err: CloudError) -> Self {
        Self::Cloud(err)
    }
}

impl From<Ipv4BridgeError> for MeshAppError {
    fn from(err: Ipv4BridgeError) -> Self {
        Self::Bridge(err)
    }
}

/// Enrolls `new_node` into `(nodes, flows)` and validates ULA address uniqueness.
///
/// Complexity: $O(\lvert P \rvert \log \lvert P \rvert + \lvert F \rvert \log \lvert F \rvert)$
/// time and $O(\lvert P \rvert + \lvert F \rvert)$ auxiliary space.
pub fn enroll(
    mut nodes: Vec<MeshNodeSpec>,
    flows: Vec<MeshFlow>,
    new_node: MeshNodeSpec,
) -> Result<MeshCanon, MeshAppError> {
    if nodes.iter().any(|n| n.node_id == new_node.node_id) {
        return Err(MeshAppError::Domain(MeshDomainError::DuplicateNodeId(
            new_node.node_id,
        )));
    }
    nodes.push(new_node);
    let canon = MeshCanon::new(nodes, flows);
    let _ = compile_addresses(&canon)?;
    Ok(canon)
}

/// Admits and converges `canon` onto `interface` for `local_node_id` via [`MeshControlPlane`].
///
/// Complexity: $O((\lvert P \rvert + \lvert O \rvert) \log (\lvert P \rvert + \lvert O \rvert) + b)$
/// time and $O(\lvert P \rvert + \lvert O \rvert + b)$ auxiliary space, where $b$ is the rendered
/// `/etc/hosts` and `nftables` policy byte length.
pub fn admit<M: MeshControlPlane>(
    control: &M,
    interface: &str,
    local_node_id: &str,
    canon: &MeshCanon,
) -> Result<PeerDiff, MeshAppError> {
    let _ = compile_addresses(canon)?;
    let diff = control.apply_peer_set(interface, local_node_id, canon)?;
    control.apply_hosts_block(canon)?;
    control.apply_nftables(local_node_id, canon)?;
    Ok(diff)
}

/// Revokes `target_node_id` in `canon` and converges the updated peer set, `/etc/hosts`,
/// and `nftables` policy via [`MeshControlPlane`].
///
/// Complexity: $O((\lvert P \rvert + \lvert O \rvert) \log (\lvert P \rvert + \lvert O \rvert) + b)$
/// time and $O(\lvert P \rvert + \lvert O \rvert + b)$ auxiliary space.
pub fn revoke<M: MeshControlPlane>(
    control: &M,
    interface: &str,
    local_node_id: &str,
    canon: &MeshCanon,
    target_node_id: &str,
) -> Result<(MeshCanon, PeerDiff), MeshAppError> {
    let mut found = false;
    let nodes: Vec<MeshNodeSpec> = canon
        .nodes()
        .iter()
        .cloned()
        .map(|mut node| {
            if node.node_id == target_node_id {
                found = true;
                node.revoked = true;
            }
            node
        })
        .collect();
    if !found {
        return Err(MeshAppError::UnknownNode(target_node_id.to_owned()));
    }
    let updated = MeshCanon::new(nodes, canon.flows().to_vec());
    let diff = admit(control, interface, local_node_id, &updated)?;
    Ok((updated, diff))
}

/// Cloud instance interface target for leased on-demand IPv4 bridge attach/detach.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ipv4BridgeTarget {
    /// GCP project ID.
    pub project_id: String,
    /// GCP zone containing the hub instance.
    pub zone: String,
    /// Hub instance name.
    pub instance_name: String,
    /// Network interface name (for example `nic0`).
    pub network_interface: String,
    /// Access config resource name (for example `nomos-ipv4-bridge`).
    pub access_config_name: String,
}

/// Operator or timer action driving [`ipv4_bridge`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ipv4BridgeAction {
    /// Activate or renew the leased IPv4 bridge bounded by `ClockStamp` and K4 budget.
    Attach {
        /// Current suspend/reboot-aware clock reading.
        now: ClockStamp,
        /// Requested lease expiration deadline.
        expires: ClockStamp,
        /// Current K4 micro-USD budget snapshot.
        budget: BudgetSnapshot,
        /// Worst-case reservation cost in micro-USD.
        worst_case_uusd: u64,
        /// Current day of month (`1..=31`).
        day_of_month: u32,
    },
    /// Periodic or post-resume clock tick; detaches if `expires` has elapsed or rebooted.
    Tick {
        /// Current suspend/reboot-aware clock reading.
        now: ClockStamp,
    },
    /// Explicit operator detach.
    Detach,
}

/// Result of stepping [`ipv4_bridge`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ipv4BridgeOutcome {
    /// Resulting pure [`Ipv4BridgeState`].
    pub state: Ipv4BridgeState,
    /// Single-RPC cloud operation if an attach or detach transition occurred.
    pub operation: Option<CloudOperation>,
}

/// Drives leased IPv4 bridge attach/detach bounded by [`ClockStamp`] and K4 budget,
/// issuing at most one [`CloudSubstrate`] RPC on `Off <-> Active` state transitions.
///
/// Complexity: $O(1)$ time and $O(1)$ auxiliary space.
pub async fn ipv4_bridge<C: CloudSubstrate>(
    cloud: &C,
    current: &Ipv4BridgeState,
    target: &Ipv4BridgeTarget,
    action: Ipv4BridgeAction,
    request_id: [u8; 16],
) -> Result<Ipv4BridgeOutcome, MeshAppError> {
    let input = match action {
        Ipv4BridgeAction::Attach {
            now,
            expires,
            budget,
            worst_case_uusd,
            day_of_month,
        } => Ipv4BridgeInput::Activate {
            now,
            expires,
            budget,
            worst_case_uusd,
            day_of_month,
        },
        Ipv4BridgeAction::Tick { now } => Ipv4BridgeInput::Tick { now },
        Ipv4BridgeAction::Detach => Ipv4BridgeInput::Deactivate,
    };

    let next = step_ipv4_bridge(current, input)?;
    let operation = match (current, &next) {
        (Ipv4BridgeState::Off, Ipv4BridgeState::Active { .. }) => Some(
            cloud
                .add_ipv4_access_config(
                    &target.project_id,
                    &target.zone,
                    &target.instance_name,
                    &target.network_interface,
                    &target.access_config_name,
                    request_id,
                )
                .await?,
        ),
        (Ipv4BridgeState::Active { .. }, Ipv4BridgeState::Off) => Some(
            cloud
                .delete_ipv4_access_config(
                    &target.project_id,
                    &target.zone,
                    &target.instance_name,
                    &target.network_interface,
                    &target.access_config_name,
                    request_id,
                )
                .await?,
        ),
        _ => None,
    };

    Ok(Ipv4BridgeOutcome {
        state: next,
        operation,
    })
}

#[cfg(test)]
mod tests {
    use std::future::Future;
    use std::pin::Pin;
    use std::sync::Mutex;

    use nomos_cloud::{
        AuthPosture, BatchJobHandle, CloudPlan, CloudResult, ScopedCloudResource, SpotBatchConfig,
        SpotWorkerSpec, TopologySpec,
    };
    use nomos_core::mesh::topology::MeshRole;
    use nomos_core::plan::Generation;
    use nomos_core::resource::Digest;
    use nomos_mesh::{MeshResult, ObservedPeer};

    use super::*;

    fn block_on_ready<F: Future>(fut: F) -> F::Output {
        use std::sync::Arc;
        use std::task::{Context, Poll, Wake, Waker};
        struct NoopWake;
        impl Wake for NoopWake {
            fn wake(self: Arc<Self>) {}
        }
        let waker = Waker::from(Arc::new(NoopWake));
        let mut cx = Context::from_waker(&waker);
        let mut fut = std::pin::pin!(fut);
        match fut.as_mut().poll(&mut cx) {
            Poll::Ready(val) => val,
            Poll::Pending => panic!("mock future returned Pending"),
        }
    }

    #[derive(Default)]
    struct MockControl {
        applied_peers: Mutex<Vec<String>>,
        hosts_calls: Mutex<usize>,
        nft_calls: Mutex<usize>,
    }

    impl MeshControlPlane for MockControl {
        fn observe_peers(&self, _interface: &str) -> MeshResult<Vec<ObservedPeer>> {
            Ok(Vec::new())
        }

        fn apply_peer_set(
            &self,
            _interface: &str,
            _local_node_id: &str,
            canon: &MeshCanon,
        ) -> MeshResult<PeerDiff> {
            let mut guard = self.applied_peers.lock().expect("lock");
            *guard = canon
                .nodes()
                .iter()
                .filter(|n| !n.revoked)
                .map(|n| n.node_id.clone())
                .collect();
            Ok(PeerDiff::default())
        }

        fn apply_hosts_block(&self, _canon: &MeshCanon) -> MeshResult<()> {
            *self.hosts_calls.lock().expect("lock") += 1;
            Ok(())
        }

        fn apply_nftables(&self, _local_node_id: &str, _canon: &MeshCanon) -> MeshResult<()> {
            *self.nft_calls.lock().expect("lock") += 1;
            Ok(())
        }
    }

    #[derive(Default)]
    struct MockCloud {
        calls: Mutex<Vec<&'static str>>,
    }

    impl CloudSubstrate for MockCloud {
        fn auth_posture<'a>(
            &'a self,
            _generation: Generation,
        ) -> Pin<Box<dyn Future<Output = CloudResult<AuthPosture>> + Send + 'a>> {
            Box::pin(async { Err(CloudError::Unsupported("mock".into())) })
        }
        fn plan_topology<'a>(
            &'a self,
            _spec: &'a TopologySpec,
        ) -> Pin<Box<dyn Future<Output = CloudResult<CloudPlan>> + Send + 'a>> {
            Box::pin(async { Err(CloudError::Unsupported("mock".into())) })
        }
        fn apply_topology<'a>(
            &'a self,
            _spec: &'a TopologySpec,
            _confirm_apply: bool,
        ) -> Pin<Box<dyn Future<Output = CloudResult<CloudPlan>> + Send + 'a>> {
            Box::pin(async { Err(CloudError::Unsupported("mock".into())) })
        }
        fn submit_spot_batch<'a>(
            &'a self,
            _config: &'a SpotBatchConfig,
        ) -> Pin<Box<dyn Future<Output = CloudResult<BatchJobHandle>> + Send + 'a>> {
            Box::pin(async { Err(CloudError::Unsupported("mock".into())) })
        }
        fn delete_batch_job<'a>(
            &'a self,
            _project_id: &'a str,
            _region: &'a str,
            _job_id: &'a str,
        ) -> Pin<Box<dyn Future<Output = CloudResult<()>> + Send + 'a>> {
            Box::pin(async { Err(CloudError::Unsupported("mock".into())) })
        }
        fn create_spot_instance<'a>(
            &'a self,
            _spec: &'a SpotWorkerSpec,
            _request_id: [u8; 16],
        ) -> Pin<Box<dyn Future<Output = CloudResult<CloudOperation>> + Send + 'a>> {
            Box::pin(async { Err(CloudError::Unsupported("mock".into())) })
        }
        fn delete_spot_instance<'a>(
            &'a self,
            _project_id: &'a str,
            _zone: &'a str,
            _instance_name: &'a str,
            _request_id: [u8; 16],
        ) -> Pin<Box<dyn Future<Output = CloudResult<CloudOperation>> + Send + 'a>> {
            Box::pin(async { Err(CloudError::Unsupported("mock".into())) })
        }
        fn poll_operation_once<'a>(
            &'a self,
            _operation_link: &'a str,
        ) -> Pin<Box<dyn Future<Output = CloudResult<CloudOperation>> + Send + 'a>> {
            Box::pin(async { Err(CloudError::Unsupported("mock".into())) })
        }
        fn list_scoped_resources<'a>(
            &'a self,
            _project_id: &'a str,
            _zone: &'a str,
        ) -> Pin<Box<dyn Future<Output = CloudResult<Vec<ScopedCloudResource>>> + Send + 'a>>
        {
            Box::pin(async { Err(CloudError::Unsupported("mock".into())) })
        }
        fn add_ipv4_access_config<'a>(
            &'a self,
            _project_id: &'a str,
            _zone: &'a str,
            _instance_name: &'a str,
            _network_interface: &'a str,
            _access_config_name: &'a str,
            _request_id: [u8; 16],
        ) -> Pin<Box<dyn Future<Output = CloudResult<CloudOperation>> + Send + 'a>> {
            self.calls.lock().expect("lock").push("add");
            Box::pin(async {
                Ok(CloudOperation {
                    name: "op-add".into(),
                    self_link: "https://compute.googleapis.com/compute/v1/projects/nomos-dev/zones/us-central1-a/operations/op-add".into(),
                    status: "DONE".into(),
                    done: true,
                })
            })
        }
        fn delete_ipv4_access_config<'a>(
            &'a self,
            _project_id: &'a str,
            _zone: &'a str,
            _instance_name: &'a str,
            _network_interface: &'a str,
            _access_config_name: &'a str,
            _request_id: [u8; 16],
        ) -> Pin<Box<dyn Future<Output = CloudResult<CloudOperation>> + Send + 'a>> {
            self.calls.lock().expect("lock").push("delete");
            Box::pin(async {
                Ok(CloudOperation {
                    name: "op-del".into(),
                    self_link: "https://compute.googleapis.com/compute/v1/projects/nomos-dev/zones/us-central1-a/operations/op-del".into(),
                    status: "DONE".into(),
                    done: true,
                })
            })
        }
    }

    fn node(id: &str, role: MeshRole, byte: u8) -> MeshNodeSpec {
        MeshNodeSpec {
            node_id: id.to_owned(),
            site_id: 1,
            pubkey_digest: Digest::from_bytes([byte; 32]),
            role,
            endpoint: (role == MeshRole::Hub).then(|| "[2001:db8::1]:51820".to_owned()),
            revoked: false,
        }
    }

    #[test]
    fn enroll_admit_and_revoke_converge_control_plane() {
        let hub = node("hub-gcp", MeshRole::Hub, 1);
        let edge = node("fedora-blade", MeshRole::Edge, 2);
        let canon = enroll(vec![hub], Vec::new(), edge).expect("enroll");

        let ctrl = MockControl::default();
        admit(&ctrl, "wg-nomos", "hub-gcp", &canon).expect("admit");
        assert_eq!(
            *ctrl.applied_peers.lock().expect("lock"),
            vec!["fedora-blade".to_owned(), "hub-gcp".to_owned()]
        );

        let (updated, _) =
            revoke(&ctrl, "wg-nomos", "hub-gcp", &canon, "fedora-blade").expect("revoke");
        assert_eq!(
            *ctrl.applied_peers.lock().expect("lock"),
            vec!["hub-gcp".to_owned()]
        );
        assert!(
            updated
                .nodes()
                .iter()
                .find(|n| n.node_id == "fedora-blade")
                .expect("edge")
                .revoked
        );
    }

    #[test]
    fn ipv4_bridge_attaches_and_expires_on_clock_stamp_tick() {
        block_on_ready(async {
            let cloud = MockCloud::default();
            let target = Ipv4BridgeTarget {
                project_id: "nomos-dev".into(),
                zone: "us-central1-a".into(),
                instance_name: "hub-gcp".into(),
                network_interface: "nic0".into(),
                access_config_name: "nomos-ipv4-bridge".into(),
            };
            let boot_id_hash = Digest::from_bytes([42u8; 32]);
            let now = ClockStamp {
                boottime_ns: 1_000_000_000,
                boot_id_hash,
                wall_epoch_secs: 1_700_000_000,
            };
            let expires = ClockStamp {
                boottime_ns: 2_000_000_000,
                boot_id_hash,
                wall_epoch_secs: 1_700_000_001,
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
            let out1 = ipv4_bridge(
                &cloud,
                &Ipv4BridgeState::Off,
                &target,
                Ipv4BridgeAction::Attach {
                    now,
                    expires,
                    budget,
                    worst_case_uusd: 100_000,
                    day_of_month: 12,
                },
                [1u8; 16],
            )
            .await
            .expect("attach");
            assert!(matches!(out1.state, Ipv4BridgeState::Active { .. }));
            assert_eq!(out1.operation.expect("op").name, "op-add");

            let out2 = ipv4_bridge(
                &cloud,
                &out1.state,
                &target,
                Ipv4BridgeAction::Tick {
                    now: ClockStamp {
                        boottime_ns: 2_500_000_000,
                        boot_id_hash,
                        wall_epoch_secs: 1_700_000_002,
                    },
                },
                [2u8; 16],
            )
            .await
            .expect("tick expire");
            assert_eq!(out2.state, Ipv4BridgeState::Off);
            assert_eq!(out2.operation.expect("op").name, "op-del");
            assert_eq!(*cloud.calls.lock().expect("lock"), vec!["add", "delete"]);
        });
    }
}
