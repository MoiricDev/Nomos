use super::{ACTIONS, Arm, Config, Device, Editor, Input, Program, Query, Result, Value, Weights};
use candle_nn::ops::softmax;
use serde_json::json;
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::time::Instant;

const RELEASE_ROUNDS: usize = 3;
const METHODS: [&str; 6] = [
    "one_at_a_time",
    "all_at_once",
    "flow_greedy",
    "confidence_greedy",
    "flow_sampled",
    "confidence_sampled",
];

struct Slot {
    position: usize,
    release_round: usize,
    category_draw: f64,
}

fn masked_slots(input: &Input, random: &mut Weights) -> Vec<Slot> {
    input
        .template
        .iter()
        .enumerate()
        .filter(|(_, value)| value.is_none())
        .map(|(position, _)| {
            // 2^64 has remainder 1 modulo 3. Dropping zero makes the draw exact.
            let mut clock = random.next();
            while clock == 0 {
                clock = random.next();
            }
            Slot {
                position,
                release_round: (clock % RELEASE_ROUNDS as u64) as usize,
                category_draw: (random.next() >> 11) as f64 / (1u64 << 53) as f64,
            }
        })
        .collect()
}

#[derive(Clone, Copy)]
enum Release {
    All,
    Independent,
    ByConfidence,
}

struct Repair {
    program: Program,
    calls: usize,
    rows: usize,
    releases: Vec<usize>,
}

fn repair(
    editor: &Editor,
    input: &Input,
    slots: &[Slot],
    release: Release,
    sample: bool,
    device: &Device,
) -> Result<Repair> {
    let mut working = input.template.clone();
    let mut calls = 0;
    let mut rows = 0;
    let mut releases = Vec::with_capacity(RELEASE_ROUNDS);
    for round in 0..RELEASE_ROUNDS {
        let remaining: Vec<_> = slots
            .iter()
            .filter(|slot| working[slot.position].is_none())
            .collect();
        if remaining.is_empty() {
            break;
        }
        let features = remaining
            .iter()
            .flat_map(|slot| input.features(&working, slot.position, Arm::Masked))
            .collect();
        let scores =
            softmax(&editor.forward(features, remaining.len(), device)?, 1)?.to_vec2::<f32>()?;
        calls += 1;
        rows += remaining.len();
        let mut ranked = Vec::with_capacity(remaining.len());
        for (slot, row) in remaining.iter().zip(&scores) {
            let mut best = (0, f32::NEG_INFINITY);
            for (index, &score) in row.iter().enumerate() {
                if !score.is_finite() {
                    return Err("editing returned a nonfinite score".into());
                }
                if score > best.1 {
                    best = (index, score);
                }
            }
            let action = if sample {
                let mut cut = slot.category_draw * row.iter().map(|&p| f64::from(p)).sum::<f64>();
                row.iter()
                    .position(|&probability| {
                        cut -= f64::from(probability);
                        cut < 0.
                    })
                    .unwrap_or(ACTIONS - 1)
            } else {
                best.0
            };
            ranked.push((slot, action, best.1));
        }
        let batch = if matches!(release, Release::All) {
            remaining.len()
        } else {
            slots
                .iter()
                .filter(|slot| slot.release_round == round)
                .count()
        };
        match release {
            Release::All => {}
            Release::Independent => ranked.retain(|(slot, _, _)| slot.release_round == round),
            Release::ByConfidence => {
                ranked
                    .sort_by(|left, right| right.2.partial_cmp(&left.2).unwrap_or(Ordering::Equal));
            }
        }
        for (slot, action, _) in ranked.into_iter().take(batch) {
            working[slot.position] = Some(action);
        }
        releases.push(batch);
    }
    let program = working
        .into_iter()
        .collect::<Option<_>>()
        .ok_or("release rounds left an unresolved slot")?;
    Ok(Repair {
        program,
        calls,
        rows,
        releases,
    })
}

fn infer(
    method: usize,
    editor: &Editor,
    input: &Input,
    slots: &[Slot],
    device: &Device,
) -> Result<Repair> {
    match method {
        0 => {
            let slots = slots.len();
            Ok(Repair {
                program: editor.repair(input, Arm::Masked, device)?,
                calls: slots,
                rows: (slots * (slots + 1)) / 2,
                releases: vec![1; slots],
            })
        }
        1 => repair(editor, input, slots, Release::All, false, device),
        2 | 4 => repair(
            editor,
            input,
            slots,
            Release::Independent,
            method == 4,
            device,
        ),
        3 | 5 => repair(
            editor,
            input,
            slots,
            Release::ByConfidence,
            method == 5,
            device,
        ),
        _ => unreachable!(),
    }
}

pub(super) fn compare(
    editor: &Editor,
    queries: &[Query],
    config: &Config,
    device: &Device,
) -> Result<BTreeMap<&'static str, Vec<Value>>> {
    let mut stream = Weights::new(config.seed ^ 0x4dd3_8f07_a0ce_2c1b);
    let mut arms: BTreeMap<_, _> = METHODS
        .iter()
        .map(|&name| (name, Vec::with_capacity(queries.len())))
        .collect();
    let warmup = masked_slots(&queries[0].input, &mut Weights::new(u64::MAX));
    for method in 0..METHODS.len() {
        infer(method, editor, &queries[0].input, &warmup, device)?;
    }
    for (case, query) in queries.iter().enumerate() {
        let step_start = Instant::now();
        let slots = masked_slots(&query.input, &mut stream);
        let assignment_ns = step_start.elapsed().as_nanos() as u64;
        for offset in 0..METHODS.len() {
            let method = (case + offset) % METHODS.len();
            let start = Instant::now();
            let repair = infer(method, editor, &query.input, &slots, device)?;
            let elapsed_ns = start.elapsed().as_nanos() as u64;
            arms.get_mut(METHODS[method]).unwrap().push(json!({
                "id": query.id, "program": repair.program, "calls": repair.calls,
                "rows": repair.rows, "releases": repair.releases,
                "elapsed_ns": elapsed_ns + if method >= 2 { assignment_ns } else { 0 },
            }));
        }
    }
    Ok(arms)
}
