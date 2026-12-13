mod common;

use common::{SimulatedCloud, run_chaos_seed, spec_hash};
use green_reconciler::StableDiGraph;
use green_reconciler::engine::{
    DomainCommand, DomainEvent, EdgeKind, Generation, MAX_RETRIES, MonoTime, Operation,
    ReconcilerCore, ResourceNode, ResourceState, Routed, WalRecord,
};

fn exec_cloud(cloud: &mut SimulatedCloud, cmd: &DomainCommand, salt: u64) -> [u8; 32] {
    let DomainCommand::ExecuteOp {
        urn,
        op,
        effective_spec_hash,
        idempotency_key,
    } = cmd
    else {
        panic!("expected ExecuteOp");
    };
    cloud.execute_commit(urn, *op, *effective_spec_hash, *idempotency_key, salt)
}

#[test]
fn generation_fencing_drops_stale_completions() {
    let mut g = StableDiGraph::new();
    let root = g.add_node(ResourceNode::new("vpc", spec_hash(b"vpc-v1")));
    let mut core = ReconcilerCore::new(g, 2, 1).unwrap();

    let step1 = core.step_batch(vec![], MonoTime(0));
    let old_gen = step1.commands[0].generation;
    assert_eq!(old_gen, Generation(1));

    let step2 = core.step_batch(
        vec![Routed {
            node: root,
            generation: old_gen,
            payload: DomainEvent::OpTimedOut,
        }],
        MonoTime(50),
    );
    core.assert_invariants();
    assert!(matches!(
        step2.commands[0].payload,
        DomainCommand::InspectByIdempotencyKey { .. }
    ));

    let step3 = core.step_batch(
        vec![Routed {
            node: root,
            generation: old_gen,
            payload: DomainEvent::OpSucceeded {
                actual_checksum: [0xAA; 32],
            },
        }],
        MonoTime(60),
    );
    core.assert_invariants();
    assert!(step3.commands.is_empty());
    assert!(matches!(
        core.graph()[root].state,
        ResourceState::SuspectInspecting { .. }
    ));
}

#[test]
fn retryable_failures_exhaust_budget_and_poison_dependents() {
    let mut g = StableDiGraph::new();
    let vpc = g.add_node(ResourceNode::new("vpc", spec_hash(b"vpc")));
    let subnet = g.add_node(ResourceNode::new("subnet", spec_hash(b"subnet")));
    let vm = g.add_node(ResourceNode::new("vm", spec_hash(b"vm")));
    g.add_edge(vpc, subnet, EdgeKind::HardDependency);
    g.add_edge(subnet, vm, EdgeKind::OutputBinding);

    let mut core = ReconcilerCore::new(g, 4, 1).unwrap();
    let mut now = MonoTime(0);

    for attempt in 1..=MAX_RETRIES {
        let step = core.step_batch(vec![], now);
        let cmd = &step.commands[0];
        let fail_step = core.step_batch(
            vec![Routed {
                node: vpc,
                generation: cmd.generation,
                payload: DomainEvent::OpFailed {
                    error: format!("transient failure #{attempt}"),
                    retryable: true,
                },
            }],
            now,
        );
        core.assert_invariants();

        if attempt < MAX_RETRIES {
            let wakeup = fail_step.next_wakeup.expect("backoff timer scheduled");
            assert!(wakeup > now);
            now = wakeup;
        } else {
            assert!(core.is_quiescent());
            assert_eq!(core.summary().poisoned, 3);
        }
    }
}

#[test]
fn merkle_dag_causal_invalidation_cancels_and_reconverges_children() {
    let mut g = StableDiGraph::new();
    let ext_ip = g.add_node(ResourceNode::new("ctrl-ext-ipv6", spec_hash(b"ip-v1")));
    let vm = g.add_node(ResourceNode::new("node-ctrl", spec_hash(b"vm-v1")));
    let wg = g.add_node(ResourceNode::new("wg-peer-ctrl", spec_hash(b"wg-v1")));
    g.add_edge(ext_ip, vm, EdgeKind::OutputBinding);
    g.add_edge(vm, wg, EdgeKind::OutputBinding);

    let mut cloud = SimulatedCloud::new();
    let mut core = ReconcilerCore::new(g, 4, 1).unwrap();

    let s1 = core.step_batch(vec![], MonoTime(0));
    let cmd_ip = s1.commands[0].clone();
    let ip_sum_v1 = exec_cloud(&mut cloud, &cmd_ip.payload, 1);

    let s2 = core.step_batch(
        vec![Routed {
            node: ext_ip,
            generation: cmd_ip.generation,
            payload: DomainEvent::OpSucceeded {
                actual_checksum: ip_sum_v1,
            },
        }],
        MonoTime(10),
    );
    let cmd_vm_stale = s2.commands.iter().find(|c| c.node == vm).unwrap().clone();

    let s3 = core.apply_external_spec_change(ext_ip, spec_hash(b"ip-v2"), MonoTime(20));
    core.assert_invariants();
    assert!(s3.commands.iter().any(|c| {
        c.node == vm
            && c.generation == cmd_vm_stale.generation
            && matches!(c.payload, DomainCommand::CancelInFlight)
    }));
    assert!(matches!(core.graph()[vm].state, ResourceState::Blocked));

    let cmd_ip_v2 = s3
        .commands
        .iter()
        .find(|c| c.node == ext_ip)
        .unwrap()
        .clone();
    let ip_sum_v2 = exec_cloud(&mut cloud, &cmd_ip_v2.payload, 2);

    let s4 = core.step_batch(
        vec![
            Routed {
                node: vm,
                generation: cmd_vm_stale.generation,
                payload: DomainEvent::OpSucceeded {
                    actual_checksum: [0x99; 32],
                },
            },
            Routed {
                node: ext_ip,
                generation: cmd_ip_v2.generation,
                payload: DomainEvent::OpSucceeded {
                    actual_checksum: ip_sum_v2,
                },
            },
        ],
        MonoTime(30),
    );
    let cmd_vm_v2 = s4.commands.iter().find(|c| c.node == vm).unwrap().clone();
    assert_ne!(cmd_vm_v2.generation, cmd_vm_stale.generation);
    let vm_sum = exec_cloud(&mut cloud, &cmd_vm_v2.payload, 1);

    let s5 = core.step_batch(
        vec![Routed {
            node: vm,
            generation: cmd_vm_v2.generation,
            payload: DomainEvent::OpSucceeded {
                actual_checksum: vm_sum,
            },
        }],
        MonoTime(40),
    );
    let cmd_wg = s5.commands[0].clone();
    let wg_sum = exec_cloud(&mut cloud, &cmd_wg.payload, 1);
    let s6 = core.step_batch(
        vec![Routed {
            node: wg,
            generation: cmd_wg.generation,
            payload: DomainEvent::OpSucceeded {
                actual_checksum: wg_sum,
            },
        }],
        MonoTime(50),
    );
    assert!(s6.commands.is_empty());
    assert!(core.is_quiescent());
    assert_eq!(core.summary().converged, 3);
}

#[test]
fn crash_after_wal_intent_recovers_zombie_via_inspect_without_duplication() {
    let build_graph = || {
        let mut g = StableDiGraph::new();
        let vpc = g.add_node(ResourceNode::new("vpc", spec_hash(b"vpc")));
        let vm = g.add_node(ResourceNode::new("vm", spec_hash(b"vm")));
        g.add_edge(vpc, vm, EdgeKind::HardDependency);
        (g, vpc, vm)
    };

    let mut cloud = SimulatedCloud::new();
    let mut wal: Vec<WalRecord> = Vec::new();
    let (g1, _vpc1, _vm1) = build_graph();
    let mut core1 = ReconcilerCore::new(g1, 2, 1).unwrap();
    let s1 = core1.step_batch(vec![], MonoTime(0));
    wal.extend(s1.wal_deltas);
    exec_cloud(&mut cloud, &s1.commands[0].payload, 1);
    drop(core1);

    let (g2, vpc2, vm2) = build_graph();
    let mut core2 = ReconcilerCore::recover_from_wal(g2, &wal, 2, 2, MonoTime(0)).unwrap();
    assert!(matches!(
        core2.graph()[vpc2].state,
        ResourceState::Suspect { .. }
    ));

    let s2 = core2.step_batch(vec![], MonoTime(0));
    assert!(s2.wal_deltas.is_empty());
    let inspect_cmd = &s2.commands[0];
    let DomainCommand::InspectByIdempotencyKey {
        idempotency_key, ..
    } = &inspect_cmd.payload
    else {
        panic!("expected InspectByIdempotencyKey");
    };

    let s3 = core2.step_batch(
        vec![Routed {
            node: vpc2,
            generation: inspect_cmd.generation,
            payload: cloud.inspect(idempotency_key),
        }],
        MonoTime(10),
    );
    core2.assert_invariants();
    assert!(matches!(
        core2.graph()[vpc2].state,
        ResourceState::Converged { .. }
    ));
    assert_eq!(cloud.live["vpc"].create_count, 1);
    assert!(matches!(
        s3.commands.iter().find(|c| c.node == vm2).unwrap().payload,
        DomainCommand::ExecuteOp {
            op: Operation::Create,
            ..
        }
    ));
}

#[test]
fn backoff_survives_cold_restart_with_relative_duration_and_new_boot_epoch() {
    let build_graph = || {
        let mut g = StableDiGraph::new();
        let node = g.add_node(ResourceNode::new("node-ctrl", spec_hash(b"ctrl")));
        (g, node)
    };

    let mut wal = Vec::new();
    let (g1, idx1) = build_graph();
    let mut core1 = ReconcilerCore::new(g1, 1, 1).unwrap();
    let s1 = core1.step_batch(vec![], MonoTime(50_000));
    wal.extend(s1.wal_deltas);
    let s2 = core1.step_batch(
        vec![Routed {
            node: idx1,
            generation: s1.commands[0].generation,
            payload: DomainEvent::OpFailed {
                error: "rate limited".to_owned(),
                retryable: true,
            },
        }],
        MonoTime(50_000),
    );
    wal.extend(s2.wal_deltas);
    assert_eq!(s2.next_wakeup, Some(MonoTime(50_100)));

    let (g2, idx2) = build_graph();
    let mut core2 = ReconcilerCore::recover_from_wal(g2, &wal, 2, 1, MonoTime(0)).unwrap();

    let early = core2.step_batch(vec![], MonoTime(99));
    assert!(early.commands.is_empty());
    assert_eq!(early.next_wakeup, Some(MonoTime(100)));

    let due = core2.step_batch(vec![], MonoTime(100));
    assert_eq!(due.commands.len(), 1);
    assert!(matches!(
        core2.graph()[idx2].state,
        ResourceState::InFlight { attempt: 2, .. }
    ));
}

#[test]
fn chaos_fuzz_200_seeds_on_green_infra_topology_preserves_all_invariants() {
    for seed in 0..200u64 {
        run_chaos_seed(seed);
    }
}
