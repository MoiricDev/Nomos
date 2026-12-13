use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::error::Error;
use std::io::{self, BufRead, Write};

const MASK: usize = 2;
const OUTCOMES: [[usize; 2]; 4] = [[0, 0], [0, 1], [1, 0], [1, 1]];
const FINAL: [usize; 4] = [0, 1, 3, 4];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    id: String,
    case: Case,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Case {
    MaskedDfm {
        target: [f64; 4],
        steps: usize,
        draws: u64,
        seed: u64,
    },
    MemoryReplay {
        journal: Vec<MemoryEvent>,
        revision: usize,
    },
    TypedAdmission {
        grant: Grant,
        request: Value,
    },
}

struct SplitMix64(u64);

impl SplitMix64 {
    fn uniform(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut bits = self.0;
        bits = (bits ^ (bits >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        bits = (bits ^ (bits >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((bits ^ (bits >> 31)) >> 11) as f64 / ((1_u64 << 53) as f64)
    }
}

fn coordinate_transition(state: [usize; 2], target: &[f64; 4], reveal: f64) -> [[f64; 3]; 2] {
    let mut posterior = [[0.0; 2]; 2];
    let mut compatible_mass = 0.0;
    for (bits, mass) in OUTCOMES.iter().zip(target) {
        if (0..2).all(|i| state[i] == MASK || state[i] == bits[i]) {
            compatible_mass += mass;
            for i in 0..2 {
                posterior[i][bits[i]] += mass;
            }
        }
    }
    let mut kernel = [[0.0; 3]; 2];
    for i in 0..2 {
        if state[i] == MASK {
            for bit in 0..2 {
                kernel[i][bit] = reveal * posterior[i][bit] / compatible_mass;
            }
            kernel[i][MASK] = 1.0 - reveal;
        } else {
            kernel[i][state[i]] = 1.0;
        }
    }
    kernel
}

fn dfm(
    target: [f64; 4],
    steps: usize,
    draws: u64,
    seed: u64,
    trace: bool,
) -> Result<Value, &'static str> {
    if !(1..=256).contains(&steps)
        || !(1..=100_000).contains(&draws)
        || !target.iter().all(|x| x.is_finite() && *x > 0.0)
        || (target.iter().sum::<f64>() - 1.0).abs() > 1e-12
    {
        return Err("invalid finite masked flow case");
    }
    let mut law = [0.0; 9];
    law[8] = 1.0;
    let mut samples = vec![8; draws as usize];
    let mut random = SplitMix64(seed);
    let mut frames = Vec::new();
    for step in 0..steps {
        // For kappa(t) = t and h = 1/N, h * kappa'(t)/(1-kappa(t)) = 1/(N-step).
        let reveal = 1.0 / (steps - step) as f64;
        let kernels: [_; 9] = std::array::from_fn(|state| {
            coordinate_transition([state / 3, state % 3], &target, reveal)
        });
        let mut next = [0.0; 9];
        for (old, kernel) in kernels.iter().enumerate() {
            for new in 0..9 {
                next[new] += law[old] * kernel[0][new / 3] * kernel[1][new % 3];
            }
        }
        if trace {
            frames.push(json!({
                "step": step + 1,
                "reveal_probability": reveal,
                "mass_before": law,
                "mass_after": next,
                "both_masked_coordinate_kernels": kernels[8],
            }));
        }
        law = next;
        for sample in &mut samples {
            let kernel = &kernels[*sample];
            let [left, right] = std::array::from_fn(|i| {
                let u = random.uniform();
                if u < kernel[i][0] {
                    0
                } else if u < kernel[i][0] + kernel[i][1] {
                    1
                } else {
                    MASK
                }
            });
            *sample = 3 * left + right;
        }
    }
    let mut counts = [0_u64; 9];
    for sample in samples {
        counts[sample] += 1;
    }
    if FINAL.map(|state| counts[state]).iter().sum::<u64>() != draws
        || (FINAL.map(|state| law[state]).iter().sum::<f64>() - 1.0).abs() > 1e-12
    {
        return Err("masked states persisted past the terminal step");
    }
    let mut prediction = json!({
        "kind": "dfm_endpoint",
        "euler_endpoint": FINAL.map(|state| law[state]),
        "sample_counts": FINAL.map(|state| counts[state]),
    });
    if trace {
        prediction["flow_trace"] = json!(frames);
    }
    Ok(prediction)
}

#[derive(Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct MemoryEvent {
    event_id: String,
    key: String,
    value: i32,
}

fn memory(journal: &[MemoryEvent], revision: usize) -> Value {
    let Some(prefix) = journal.get(..revision) else {
        return json!({"kind": "memory_state", "status": "unknown_revision"});
    };
    let mut state = BTreeMap::new();
    let mut seen = HashMap::new();
    let mut duplicates = Vec::new();
    let mut conflicts = Vec::new();
    for (index, event) in prefix.iter().enumerate() {
        match seen.entry(&event.event_id) {
            std::collections::hash_map::Entry::Vacant(entry) => {
                entry.insert(event);
                state.insert(&event.key, event.value);
            }
            std::collections::hash_map::Entry::Occupied(entry) => {
                if *entry.get() == event {
                    duplicates.push(index);
                } else {
                    conflicts.push(index);
                }
            }
        }
    }
    json!({
        "kind": "memory_state", "status": "reconstructed", "state": state,
        "duplicates": duplicates, "conflicts": conflicts,
    })
}

#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Operation {
    Read,
    Apply,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Grant {
    principal: String,
    resource: String,
    revision: u32,
    operations: Vec<Operation>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    principal: String,
    resource: String,
    revision: u32,
    operation: Operation,
}

fn admission(grant: Grant, value: Value) -> Value {
    let unscoped = value.get("principal").and_then(Value::as_str) == Some(&grant.principal)
        && matches!(
            value.get("operation").and_then(Value::as_str),
            Some("read" | "apply")
        );
    let reason = match serde_json::from_value::<Request>(value) {
        Err(_) => "malformed",
        Ok(request) if request.principal != grant.principal => "principal",
        Ok(request) if request.resource != grant.resource => "resource",
        Ok(request) if request.revision != grant.revision => "revision",
        Ok(request) if !grant.operations.contains(&request.operation) => "operation",
        Ok(_) => "allowed",
    };
    json!({
        "kind": "admission_decision", "admit": reason == "allowed",
        "reason": reason, "unscoped_control_admit": unscoped,
    })
}

fn main() -> Result<(), Box<dyn Error>> {
    let trace = match std::env::args().skip(1).collect::<Vec<_>>().as_slice() {
        [] => false,
        [option] if option == "--trace" => true,
        _ => return Err("usage: violet-module-controls [--trace]".into()),
    };
    let mut output = io::BufWriter::new(io::stdout().lock());
    for line in io::stdin().lock().lines() {
        let row: Row = serde_json::from_str(&line?)?;
        let prediction = match row.case {
            Case::MaskedDfm {
                target,
                steps,
                draws,
                seed,
            } => dfm(target, steps, draws, seed, trace)?,
            Case::MemoryReplay { journal, revision } => memory(&journal, revision),
            Case::TypedAdmission { grant, request } => admission(grant, request),
        };
        serde_json::to_writer(
            &mut output,
            &json!({"id": row.id, "prediction": prediction}),
        )?;
        writeln!(output)?;
    }
    Ok(())
}
