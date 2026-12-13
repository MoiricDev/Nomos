use crate::{BenchRow, measure};
use drive_store::bundler::{BundleAccumulator, BundleEntry, SealedBundle, unpack_blob_from_bundle};
use drive_store::catalog::DriveCatalog;
use green_reconciler::engine::{DomainCommand, DomainEvent, MonoTime, ReconcilerCore, Routed};
use green_reconciler::topology::build_green_infra_topology;
use std::hint::black_box;

fn drive_to_converged(core: &mut ReconcilerCore) -> (usize, usize) {
    let mut events = Vec::new();
    let mut steps = 0usize;
    let mut wal_deltas = 0usize;
    let mut ms = 0u64;
    loop {
        let out = core.step_batch(events, MonoTime(ms));
        steps += 1;
        wal_deltas += out.wal_deltas.len();
        ms += 10;
        if core.is_quiescent() {
            return (steps, wal_deltas);
        }
        events = out
            .commands
            .into_iter()
            .filter_map(|c| match c.payload {
                DomainCommand::ExecuteOp {
                    effective_spec_hash,
                    ..
                } => Some(Routed {
                    node: c.node,
                    generation: c.generation,
                    payload: DomainEvent::OpSucceeded {
                        actual_checksum: effective_spec_hash,
                    },
                }),
                _ => None,
            })
            .collect();
    }
}

pub fn bench_reconciler() -> Vec<BenchRow> {
    let r_build = measure("reconciler::build_topo moiric 26n", 50, 1_000, |_| {
        let t = build_green_infra_topology("moiric").unwrap();
        black_box(t.total_monthly_cents);
    })
    .with_notes("26 nodes + invariants verified");

    let topo = build_green_infra_topology("moiric").unwrap();
    let mut last_steps = 0usize;
    let mut last_wal = 0usize;
    let r_conv = measure("reconciler::converge 26n DAG", 25, 500, |_| {
        let mut core = ReconcilerCore::new(topo.graph.clone(), 4, 1).unwrap();
        let (s, w) = drive_to_converged(&mut core);
        last_steps = s;
        last_wal = w;
        assert_eq!(core.summary().converged, 26);
    })
    .with_notes(format!("{last_steps} batch steps, {last_wal} WAL records"));

    let mut drift_core = ReconcilerCore::new(topo.graph.clone(), 4, 1).unwrap();
    drive_to_converged(&mut drift_core);
    let vpc_idx = drift_core
        .node_index_by_urn("gcp.vpc/green-infra-vpc")
        .unwrap();
    let mut drift_steps = 0usize;
    let mut now = 5_000u64;
    let r_drift = measure("reconciler::merkle_drift_cascade", 20, 500, |_| {
        now += 100;
        let node_gen = drift_core.graph()[vpc_idx].generation;
        let out = drift_core.step_batch(
            vec![Routed {
                node: vpc_idx,
                generation: node_gen,
                payload: DomainEvent::DriftDetected {
                    actual_checksum: [0xD4; 32],
                },
            }],
            MonoTime(now),
        );
        let mut evs: Vec<_> = out
            .commands
            .into_iter()
            .filter_map(|c| match c.payload {
                DomainCommand::ExecuteOp {
                    effective_spec_hash,
                    ..
                } => Some(Routed {
                    node: c.node,
                    generation: c.generation,
                    payload: DomainEvent::OpSucceeded {
                        actual_checksum: effective_spec_hash,
                    },
                }),
                _ => None,
            })
            .collect();
        let mut s = 1usize;
        while !drift_core.is_quiescent() {
            now += 10;
            let step = drift_core.step_batch(evs, MonoTime(now));
            s += 1;
            evs = step
                .commands
                .into_iter()
                .filter_map(|c| match c.payload {
                    DomainCommand::ExecuteOp {
                        effective_spec_hash,
                        ..
                    } => Some(Routed {
                        node: c.node,
                        generation: c.generation,
                        payload: DomainEvent::OpSucceeded {
                            actual_checksum: effective_spec_hash,
                        },
                    }),
                    _ => None,
                })
                .collect();
        }
        drift_steps = s;
    })
    .with_notes(format!("cascaded vpc subtree -> {drift_steps} steps"));
    vec![r_build, r_conv, r_drift]
}

fn make_chunks(count: usize, size: usize) -> Vec<Vec<u8>> {
    (0..count)
        .map(|i| {
            let mut buf = Vec::with_capacity(size);
            while buf.len() < size {
                let line = format!("{{\"chunk\":{i},\"urn\":\"wg.peer/node-observability\",\"lag\":0,\"seq\":{}}}\n", buf.len());
                let take = line.len().min(size - buf.len());
                buf.extend_from_slice(&line.as_bytes()[..take]);
            }
            buf
        })
        .collect()
}

pub fn bench_drive() -> Vec<BenchRow> {
    let chunks = make_chunks(256, 16 * 1024);
    let mut ratio = 0.0f64;
    let mut compressed_len = 0usize;
    let mut sealed_sample: Option<SealedBundle> = None;

    let r_seal = measure("drive::bundle_seal 4MiB zstd-3", 2, 15, |_| {
        let mut acc = BundleAccumulator::new(4 * 1024 * 1024);
        for c in &chunks {
            acc.push(c.clone());
        }
        let sealed = acc.seal().unwrap().unwrap();
        compressed_len = sealed.compressed_bytes.len();
        ratio = sealed.raw_bytes_len as f64 / compressed_len.max(1) as f64;
        sealed_sample = Some(sealed);
    });
    let mean_seal = r_seal.mean_ns;
    let r_seal = r_seal.with_notes(format!(
        "{:.1} MiB/s | {} KiB ({ratio:.1}x ratio)",
        (4.0 * 1e9) / mean_seal.max(1) as f64,
        compressed_len / 1024
    ));

    let sealed = sealed_sample.unwrap();
    let mid = &sealed.entries[128];
    let r_unpack = measure("drive::unpack 16KiB from 4MiB", 5, 50, |_| {
        let out = unpack_blob_from_bundle(
            &sealed.compressed_bytes,
            &mid.blake3_hash,
            mid.byte_offset,
            mid.byte_len,
        )
        .unwrap();
        black_box(out.len());
    })
    .with_notes("full-bundle Zstd decode amplification (256x)");

    let tmp_dir = std::env::temp_dir().join(format!("green-infra-bench-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    let mut cat = DriveCatalog::open(tmp_dir.join("bench-catalog.sqlite")).unwrap();

    let inline_items: Vec<([u8; 32], Vec<u8>)> = (0..500u32)
        .map(|i| {
            let mut d = vec![0x41u8; 4096];
            d[..4].copy_from_slice(&i.to_le_bytes());
            let mut acc = BundleAccumulator::new(1024);
            let h = acc.push(d.clone());
            (h, d)
        })
        .collect();

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let r_inline = measure("drive::catalog put_inline 4KiB", 10, 500, |i| {
        let (h, d) = &inline_items[i % inline_items.len()];
        rt.block_on(cat.put_inline(h, d)).unwrap();
    });
    let mean_in = r_inline.mean_ns;
    let r_inline = r_inline.with_notes(format!(
        "{:.1} kops/s (WAL synchronous=NORMAL)",
        1e6 / mean_in.max(1) as f64
    ));

    let bundles: Vec<SealedBundle> = (0..60u32)
        .map(|b| {
            let entries = (0..256u32)
                .map(|e| {
                    let mut h = [0u8; 32];
                    h[..4].copy_from_slice(&b.to_le_bytes());
                    h[4..8].copy_from_slice(&e.to_le_bytes());
                    BundleEntry {
                        blake3_hash: h,
                        byte_offset: u64::from(e) * 16384,
                        byte_len: 16384,
                    }
                })
                .collect();
            SealedBundle {
                bundle_id: format!("bundle-{b:04}"),
                compressed_bytes: vec![0u8; 1024],
                raw_bytes_len: 4 * 1024 * 1024,
                entries,
            }
        })
        .collect();

    let r_rec = measure("drive::catalog record_bundle 256", 10, 50, |i| {
        let idx = i % bundles.len();
        rt.block_on(cat.record_bundle(&bundles[idx], &format!("gdrive-{idx}")))
            .unwrap();
    });
    let mean_rec = r_rec.mean_ns;
    let r_rec = r_rec.with_notes(format!(
        "{:.1} tx/s (256 rows/ACID tx)",
        1e9 / mean_rec.max(1) as f64
    ));

    let r_lookup = measure("drive::catalog packed lookup", 100, 5_000, |i| {
        let b = &bundles[i % bundles.len()];
        let h = b.entries[(i * 17) % b.entries.len()].blake3_hash;
        black_box(rt.block_on(cat.lookup(&h)).unwrap());
    });
    let mean_lk = r_lookup.mean_ns;
    let r_lookup = r_lookup.with_notes(format!("{:.1} kops/s", 1e6 / mean_lk.max(1) as f64));

    drop(cat);
    let _ = std::fs::remove_dir_all(&tmp_dir);
    vec![r_seal, r_unpack, r_inline, r_rec, r_lookup]
}
