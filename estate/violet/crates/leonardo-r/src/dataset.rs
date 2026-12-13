//! Study X-38 dataset generator with exact X-34 parity for `dev` & `confirm` and disjoint `train` (N=128).
#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use leonardo_core::{
    ContentDigest, FrameVersion, LoweringBinding, OverflowSemantics, PublicVarMapping,
};
use leonardo_verify::problem::{OriginalConstraint, OriginalProblem};
use serde::{Deserialize, Serialize};

use crate::sha256::sha256_hex;

pub const NUM_CHOICES: usize = 6;
pub const EVAL_COHORT_CLUSTERS: usize = 64;
pub const TRAIN_COHORT_CLUSTERS: usize = 128;

pub const TRAIN_SEED: u64 = 0x387A_2026_1124;
pub const DEV_SEED: u64 = 0xDE00_2026_1124;
pub const CONFIRM_SEED: u64 = 0xC0AF_2026_1124;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stratum {
    ForcedChain,
    CheckedUnsat,
    PhaseTransitionHard,
}

impl Stratum {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ForcedChain => "forced_chain",
            Self::CheckedUnsat => "checked_unsat",
            Self::PhaseTransitionHard => "phase_transition_hard",
        }
    }
}

#[derive(Clone, Debug)]
pub struct X38Cluster {
    pub cohort: &'static str,
    pub cluster_id: usize,
    pub stratum: Stratum,
    pub problem: OriginalProblem,
    pub binding: LoweringBinding,
    pub choice_vars: [u32; NUM_CHOICES],
    pub root_costs: [i64; NUM_CHOICES],
}

#[derive(Serialize)]
struct ClusterDigestPayload<'a> {
    problem: &'a OriginalProblem,
    binding: &'a LoweringBinding,
    choice_vars: &'a [u32; NUM_CHOICES],
    root_costs: &'a [i64; NUM_CHOICES],
}

/// Canonical SHA-256 digest over `(problem, binding, choice_vars, root_costs)`.
pub fn cluster_digest_hex(cluster: &X38Cluster) -> String {
    let payload = ClusterDigestPayload {
        problem: &cluster.problem,
        binding: &cluster.binding,
        choice_vars: &cluster.choice_vars,
        root_costs: &cluster.root_costs,
    };
    let bytes = serde_json::to_vec(&payload).expect("cluster serialization infallible");
    sha256_hex(&bytes)
}

/// Canonical cohort SHA-256 digest over ordered per-cluster digests.
pub fn cohort_digest_hex(clusters: &[X38Cluster]) -> String {
    let mut joined = String::with_capacity(clusters.len() * 65);
    for c in clusters {
        joined.push_str(&cluster_digest_hex(c));
        joined.push('\n');
    }
    sha256_hex(joined.as_bytes())
}

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed ^ 0x9e37_79b9_7f4a_7c15)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0 ^ (self.0 >> 32)
    }

    fn gen_range(&mut self, upper: usize) -> usize {
        usize::try_from((self.next_u64() >> 16) % (upper as u64)).unwrap()
    }
}

/// Generate exact X-34 `dev` cohort (N=64, `DEV_SEED`, `confirm_shift=false`).
pub fn generate_dev_cohort() -> Vec<X38Cluster> {
    generate_cohort("dev", DEV_SEED, EVAL_COHORT_CLUSTERS, false)
}

/// Generate exact X-34 `confirm` cohort (N=64, `CONFIRM_SEED`, `confirm_shift=true`).
pub fn generate_confirm_cohort() -> Vec<X38Cluster> {
    generate_cohort("confirm", CONFIRM_SEED, EVAL_COHORT_CLUSTERS, true)
}

/// Generate strictly disjoint `train` cohort (N=128, `TRAIN_SEED`, `confirm_shift=false`).
pub fn generate_train_cohort() -> Vec<X38Cluster> {
    generate_cohort("train", TRAIN_SEED, TRAIN_COHORT_CLUSTERS, false)
}

pub fn generate_cohort(
    cohort: &'static str,
    base_seed: u64,
    n_clusters: usize,
    confirm_shift: bool,
) -> Vec<X38Cluster> {
    assert!(n_clusters.is_multiple_of(4), "cohort size must be divisible by 4 for 1:1:2 strata");
    let q = n_clusters / 4;
    let mut out = Vec::with_capacity(n_clusters);
    for idx in 0..n_clusters {
        let stratum = if idx < q {
            Stratum::ForcedChain
        } else if idx < 2 * q {
            Stratum::CheckedUnsat
        } else {
            Stratum::PhaseTransitionHard
        };
        let seed = base_seed ^ ((idx as u64 + 1).wrapping_mul(0x517c_c1b7_2722_0a95));
        out.push(build_cluster(cohort, idx, stratum, seed, confirm_shift));
    }
    out
}

fn build_cluster(
    cohort: &'static str,
    cluster_id: usize,
    stratum: Stratum,
    seed: u64,
    confirm_shift: bool,
) -> X38Cluster {
    let mut rng = Rng::new(seed);
    let choice_vars: [u32; NUM_CHOICES] = [1, 2, 3, 4, 5, 6];
    let mut constraints = vec![OriginalConstraint::ExactlyOne {
        lits: choice_vars.iter().map(|&v| i32::try_from(v).unwrap()).collect(),
    }];
    let mut next_var: u32 = 7;
    let mut var_names = BTreeMap::new();
    for (k, &v) in choice_vars.iter().enumerate() {
        var_names.insert(v, format!("profile_v{k}"));
    }

    let mut root_costs = [0i64; NUM_CHOICES];
    let mut res_terms: Vec<(i32, i64)> = Vec::new();
    let cap: i64 = if confirm_shift { 48 } else { 42 };

    match stratum {
        Stratum::ForcedChain => {
            let winner = rng.gen_range(NUM_CHOICES);
            for k in 0..NUM_CHOICES {
                let p = i32::try_from(choice_vars[k]).unwrap();
                let rc = 4 + i64::try_from(rng.gen_range(5)).unwrap();
                root_costs[k] = rc;
                res_terms.push((p, rc));
                let chain_len = 16;
                let mut prev = p;
                let mut active_vars = Vec::new();
                for _ in 0..chain_len {
                    let nv = i32::try_from(next_var).unwrap();
                    next_var += 1;
                    active_vars.push(nv);
                    constraints.push(OriginalConstraint::Clause { lits: vec![-prev, nv] });
                    prev = nv;
                }
                if k != winner {
                    let a = active_vars[chain_len - 2];
                    let b = active_vars[chain_len - 1];
                    constraints.push(OriginalConstraint::Clause { lits: vec![-p, -a, -b] });
                }
            }
        }
        Stratum::CheckedUnsat => {
            let pigeons = 6 + (cluster_id % 3);
            let holes = pigeons - 1;
            let base = next_var;
            next_var += u32::try_from(pigeons * holes).unwrap();
            add_pigeonhole(&mut constraints, base, pigeons, holes, None);
            for k in 0..NUM_CHOICES {
                let p = i32::try_from(choice_vars[k]).unwrap();
                let rc = 5 + i64::try_from(rng.gen_range(6)).unwrap();
                root_costs[k] = rc;
                res_terms.push((p, rc));
            }
        }
        Stratum::PhaseTransitionHard => {
            let winner = rng.gen_range(NUM_CHOICES);
            let trap_cheap = rng.gen_range(4) != 0;
            let has_heavy_traps = cluster_id.is_multiple_of(3);
            let mut heavy_budget = if has_heavy_traps { 2usize } else { 0usize };
            for k in 0..NUM_CHOICES {
                let p = i32::try_from(choice_vars[k]).unwrap();
                let is_win = k == winner;
                let rc = if trap_cheap {
                    if is_win {
                        9 + i64::try_from(rng.gen_range(4)).unwrap()
                    } else {
                        3 + i64::try_from(rng.gen_range(4)).unwrap()
                    }
                } else if is_win {
                    4 + i64::try_from(rng.gen_range(4)).unwrap()
                } else {
                    8 + i64::try_from(rng.gen_range(5)).unwrap()
                };
                root_costs[k] = rc;
                res_terms.push((p, rc));

                if is_win {
                    let n_sub = if confirm_shift { 28 } else { 24 };
                    let m_sub = (n_sub * 42) / 10;
                    let base = next_var;
                    next_var += u32::try_from(n_sub).unwrap();
                    let planted: Vec<bool> = (0..n_sub).map(|_| (rng.next_u64() & 1) == 1).collect();
                    add_planted_3sat(&mut constraints, base, n_sub, m_sub, &planted, p, &mut rng);
                    if planted[0] {
                        res_terms.push((i32::try_from(base).unwrap(), 4));
                    }
                } else {
                    let use_heavy = heavy_budget > 0
                        && (rng.gen_range(2) == 1 || k >= NUM_CHOICES - heavy_budget);
                    let pigeons = if use_heavy {
                        heavy_budget -= 1;
                        9
                    } else {
                        8
                    };
                    let holes = pigeons - 1;
                    let base = next_var;
                    next_var += u32::try_from(pigeons * holes).unwrap();
                    add_pigeonhole(&mut constraints, base, pigeons, holes, Some(p));
                    res_terms.push((i32::try_from(base).unwrap(), 10));
                }
            }
        }
    }

    constraints.push(OriginalConstraint::ResourceCap { terms: res_terms, max_cap: cap });
    let num_vars = usize::try_from(next_var - 1).unwrap();
    X38Cluster {
        cohort,
        cluster_id,
        stratum,
        problem: OriginalProblem { num_vars, constraints, var_names },
        binding: build_binding(num_vars),
        choice_vars,
        root_costs,
    }
}

fn add_pigeonhole(
    constraints: &mut Vec<OriginalConstraint>,
    base: u32,
    pigeons: usize,
    holes: usize,
    guard_pos_lit: Option<i32>,
) {
    let var =
        |p: usize, h: usize| i32::try_from(base + u32::try_from(p * holes + h).unwrap()).unwrap();
    for p in 0..pigeons {
        let mut clause: Vec<i32> = (0..holes).map(|h| var(p, h)).collect();
        if let Some(g) = guard_pos_lit {
            clause.push(-g);
        }
        constraints.push(OriginalConstraint::Clause { lits: clause });
    }
    for h in 0..holes {
        for p1 in 0..pigeons {
            for p2 in (p1 + 1)..pigeons {
                let mut clause = vec![-var(p1, h), -var(p2, h)];
                if let Some(g) = guard_pos_lit {
                    clause.push(-g);
                }
                constraints.push(OriginalConstraint::Clause { lits: clause });
            }
        }
    }
}

fn add_planted_3sat(
    constraints: &mut Vec<OriginalConstraint>,
    base: u32,
    n_vars: usize,
    n_clauses: usize,
    planted: &[bool],
    guard_pos_lit: i32,
    rng: &mut Rng,
) {
    for _ in 0..n_clauses {
        let mut lits = Vec::with_capacity(4);
        lits.push(-guard_pos_lit);
        let mut chosen = [0usize; 3];
        for slot in &mut chosen {
            *slot = rng.gen_range(n_vars);
        }
        let mut signs = [false; 3];
        loop {
            for s in &mut signs {
                *s = (rng.next_u64() & 1) == 1;
            }
            if (0..3).any(|i| planted[chosen[i]] == signs[i]) {
                break;
            }
        }
        for i in 0..3 {
            let v = i32::try_from(base + u32::try_from(chosen[i]).unwrap()).unwrap();
            lits.push(if signs[i] { v } else { -v });
        }
        constraints.push(OriginalConstraint::Clause { lits });
    }
}

fn build_binding(num_vars: usize) -> LoweringBinding {
    let public_var_map = (1..=num_vars)
        .map(|i| PublicVarMapping {
            name: format!("x{i}"),
            var_id: u32::try_from(i).unwrap(),
            positive_polarity: true,
            width_bits: 1,
            overflow: OverflowSemantics::Boolean,
        })
        .collect();
    LoweringBinding {
        version: FrameVersion::v1(1),
        spec_root: ContentDigest([1u8; 32]),
        source_root: ContentDigest([2u8; 32]),
        cir_schema_digest: ContentDigest([3u8; 32]),
        cir_instance_digest: ContentDigest([4u8; 32]),
        compiler_revision: "x34-v1".into(),
        compiler_executable_digest: ContentDigest([5u8; 32]),
        public_var_map,
        auxiliary_namespace: "aux".into(),
        projection_map: BTreeMap::new(),
        query_digest: ContentDigest([6u8; 32]),
        assumptions_digest: ContentDigest([7u8; 32]),
        checker_id: "varisat-checker-0.2.2".into(),
        proof_format: "varisat".into(),
    }
}
