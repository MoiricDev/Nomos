//! Definitional Boolean circuits, exact evaluator, and Tseitin equivalence CNF compiler.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum GateOp {
    Input { public_idx: usize },
    Const(bool),
    Not(usize),
    And(usize, usize),
    Or(usize, usize),
    Xor(usize, usize),
    Iff(usize, usize),
    Implies(usize, usize),
}

/// Acyclic definitional Boolean circuit over `num_public` shared observables `u`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct BoolCircuit {
    pub num_public: usize,
    pub gates: Vec<GateOp>,
    pub output_gate: usize,
}

impl BoolCircuit {
    pub fn validate(&self) -> Result<(), String> {
        if self.gates.is_empty() || self.output_gate >= self.gates.len() {
            return Err("invalid output gate index".into());
        }
        for (idx, gate) in self.gates.iter().enumerate() {
            match *gate {
                GateOp::Input { public_idx } => {
                    if public_idx >= self.num_public {
                        return Err(format!("gate {idx}: public_idx {public_idx} out of range"));
                    }
                }
                GateOp::Const(_) => {}
                GateOp::Not(a) => {
                    if a >= idx {
                        return Err(format!("gate {idx}: non-acyclic input {a}"));
                    }
                }
                GateOp::And(a, b)
                | GateOp::Or(a, b)
                | GateOp::Xor(a, b)
                | GateOp::Iff(a, b)
                | GateOp::Implies(a, b) => {
                    if a >= idx || b >= idx {
                        return Err(format!("gate {idx}: non-acyclic inputs ({a}, {b})"));
                    }
                }
            }
        }
        Ok(())
    }

    /// Ground-truth Rust evaluation of the Boolean circuit on public observation `u`.
    pub fn eval(&self, u: &[bool]) -> Result<bool, String> {
        self.validate()?;
        if u.len() != self.num_public {
            return Err(format!("expected {} public inputs, got {}", self.num_public, u.len()));
        }
        let mut vals: Vec<bool> = Vec::with_capacity(self.gates.len());
        for gate in &self.gates {
            let v = match *gate {
                GateOp::Input { public_idx } => u[public_idx],
                GateOp::Const(b) => b,
                GateOp::Not(a) => !vals[a],
                GateOp::And(a, b) => vals[a] && vals[b],
                GateOp::Or(a, b) => vals[a] || vals[b],
                GateOp::Xor(a, b) => vals[a] ^ vals[b],
                GateOp::Iff(a, b) => vals[a] == vals[b],
                GateOp::Implies(a, b) => !vals[a] || vals[b],
            };
            vals.push(v);
        }
        Ok(vals[self.output_gate])
    }
}

pub struct TseitinBundle {
    pub total_vars: usize,
    pub clauses: Vec<Vec<i32>>,
    pub d_out: i32,
    pub o_out: i32,
    pub n_out: i32,
}

/// Compile `(D, O, N)` sharing public vars `1..=num_public` and disjoint private gate vars,
/// emitting exact gate equivalences (`<->`) so `(d), (n), (-o)` and `(d), (o), (-n)` are sound.
pub fn compile_differential_tseitin(
    d: &BoolCircuit,
    o: &BoolCircuit,
    n: &BoolCircuit,
) -> Result<TseitinBundle, String> {
    d.validate()?;
    o.validate()?;
    n.validate()?;
    if d.num_public != o.num_public || d.num_public != n.num_public {
        return Err("circuits disagree on public input arity".into());
    }
    let mut next_var = i32::try_from(d.num_public).map_err(|_| "too many public vars")?;
    let mut clauses = Vec::new();
    let d_out = compile_one(d, &mut next_var, &mut clauses);
    let o_out = compile_one(o, &mut next_var, &mut clauses);
    let n_out = compile_one(n, &mut next_var, &mut clauses);
    Ok(TseitinBundle {
        total_vars: usize::try_from(next_var).unwrap(),
        clauses,
        d_out,
        o_out,
        n_out,
    })
}

fn compile_one(circuit: &BoolCircuit, next_var: &mut i32, clauses: &mut Vec<Vec<i32>>) -> i32 {
    let mut wire: Vec<i32> = Vec::with_capacity(circuit.gates.len());
    for gate in &circuit.gates {
        *next_var += 1;
        let g = *next_var;
        match *gate {
            GateOp::Input { public_idx } => {
                let p = i32::try_from(public_idx + 1).unwrap();
                // g <-> p
                clauses.push(vec![-g, p]);
                clauses.push(vec![g, -p]);
            }
            GateOp::Const(true) => clauses.push(vec![g]),
            GateOp::Const(false) => clauses.push(vec![-g]),
            GateOp::Not(a) => {
                let wa = wire[a];
                clauses.push(vec![-g, -wa]);
                clauses.push(vec![g, wa]);
            }
            GateOp::And(a, b) => {
                let (wa, wb) = (wire[a], wire[b]);
                clauses.push(vec![-g, wa]);
                clauses.push(vec![-g, wb]);
                clauses.push(vec![g, -wa, -wb]);
            }
            GateOp::Or(a, b) => {
                let (wa, wb) = (wire[a], wire[b]);
                clauses.push(vec![-wa, g]);
                clauses.push(vec![-wb, g]);
                clauses.push(vec![-g, wa, wb]);
            }
            GateOp::Xor(a, b) => {
                let (wa, wb) = (wire[a], wire[b]);
                clauses.push(vec![-g, -wa, -wb]);
                clauses.push(vec![-g, wa, wb]);
                clauses.push(vec![g, -wa, wb]);
                clauses.push(vec![g, wa, -wb]);
            }
            GateOp::Iff(a, b) => {
                let (wa, wb) = (wire[a], wire[b]);
                clauses.push(vec![-g, -wa, wb]);
                clauses.push(vec![-g, wa, -wb]);
                clauses.push(vec![g, -wa, -wb]);
                clauses.push(vec![g, wa, wb]);
            }
            GateOp::Implies(a, b) => {
                let (wa, wb) = (wire[a], wire[b]);
                clauses.push(vec![-g, -wa, wb]);
                clauses.push(vec![g, wa]);
                clauses.push(vec![g, -wb]);
            }
        }
        wire.push(g);
    }
    wire[circuit.output_gate]
}
