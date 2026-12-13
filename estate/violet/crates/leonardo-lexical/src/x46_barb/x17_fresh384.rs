//! Fresh `X-17` 1-bit near-miss probe generator (`384` roots across `3` families, `>= 96` exact
//! `equal_bag` pairs) with exhaustive `[-8, 8]^2 x {false, true}` verification and lexical baselines.
#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

use super::x17_fresh384_gen::{
    build_comparator_boundary, build_cross_clause, build_polarity_scope, fmt_fn,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum X17Family {
    ComparatorBoundary,
    PolarityScope,
    CrossClauseContradiction,
}

impl X17Family {
    pub const ALL: [Self; 3] = [
        Self::ComparatorBoundary,
        Self::PolarityScope,
        Self::CrossClauseContradiction,
    ];
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ComparatorBoundary => "comparator_boundary",
            Self::PolarityScope => "polarity_scope",
            Self::CrossClauseContradiction => "cross_clause_contradiction",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X17Witness {
    pub a: i64,
    pub b: i64,
    pub flag: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X17FreshProbe {
    pub root_id: String,
    pub family: X17Family,
    pub equal_bag: bool,
    pub anchor_rust: String,
    pub equiv_rust: String,
    pub near_miss_rust: String,
    pub witness: X17Witness,
    pub witness_count: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X17LexicalScores {
    pub total_roots: usize,
    pub equal_bag_roots: usize,
    pub jaccard_correct: usize,
    pub jaccard_ties: usize,
    pub jaccard_wrong: usize,
    pub dice_correct: usize,
    pub dice_ties: usize,
    pub dice_wrong: usize,
}

pub fn lexical_tokens(source: &str) -> Vec<String> {
    let mut bytes = source.as_bytes();
    let mut out = Vec::new();
    while let Some(lead) = bytes.iter().position(|c| !c.is_ascii_whitespace()) {
        bytes = &bytes[lead..];
        let len = if bytes[0].is_ascii_alphabetic() || bytes[0] == b'_' {
            bytes
                .iter()
                .take_while(|&&b| b.is_ascii_alphanumeric() || b == b'_')
                .count()
        } else if bytes[0].is_ascii_digit() {
            bytes.iter().take_while(|&&b| b.is_ascii_digit()).count()
        } else {
            1
        };
        let (tok, rest) = bytes.split_at(len);
        out.push(String::from_utf8_lossy(tok).into_owned());
        bytes = rest;
    }
    out
}

fn sorted_tokens(s: &str) -> Vec<String> {
    let mut t = lexical_tokens(s);
    t.sort();
    t
}

/// Generate all `384` fresh `X-17` 1-bit near-miss probes (`128` per family, `192` exact `equal_bag`)
/// with exhaustive `[-8, 8]^2 x {false, true}` equivalence and witness verification.
pub fn generate_x17_fresh384_probes() -> Vec<X17FreshProbe> {
    let mut out = Vec::with_capacity(384);
    let mut seen_anchors = BTreeSet::new();
    let mut g_idx = 0usize;
    for family in X17Family::ALL {
        for local in 0..128usize {
            let equal_bag = local < 64;
            let (anchor, equiv, near) = match family {
                X17Family::ComparatorBoundary => build_comparator_boundary(local, equal_bag),
                X17Family::PolarityScope => build_polarity_scope(local, equal_bag),
                X17Family::CrossClauseContradiction => build_cross_clause(local, equal_bag),
            };
            let root_id = format!("x17-fresh-{g_idx:03}");
            let (anchor_rust, equiv_rust, near_miss_rust) = (
                fmt_fn("probe_eval", &anchor),
                fmt_fn("probe_eval", &equiv),
                fmt_fn("probe_eval", &near),
            );
            assert!(
                seen_anchors.insert((family, anchor_rust.clone())),
                "duplicate anchor {root_id}"
            );
            assert_ne!(
                equiv_rust, near_miss_rust,
                "identical equiv/near_miss on {root_id}"
            );
            if equal_bag {
                assert_eq!(
                    sorted_tokens(&equiv_rust),
                    sorted_tokens(&near_miss_rust),
                    "equal_bag mismatch on {root_id}"
                );
            }
            let (mut witness, mut witness_count) = (None, 0usize);
            for a in -8..=8 {
                for b in -8..=8 {
                    for flag in [false, true] {
                        let va = anchor.eval(a, b, flag);
                        assert_eq!(
                            va,
                            equiv.eval(a, b, flag),
                            "equiv discrepancy on {root_id} at ({a},{b},{flag})"
                        );
                        if va != near.eval(a, b, flag) {
                            witness_count += 1;
                            if witness.is_none() {
                                witness = Some(X17Witness { a, b, flag });
                            }
                        }
                    }
                }
            }
            out.push(X17FreshProbe {
                root_id,
                family,
                equal_bag,
                anchor_rust,
                equiv_rust,
                near_miss_rust,
                witness: witness.unwrap_or_else(|| panic!("no finite-domain witness")),
                witness_count,
            });
            g_idx += 1;
        }
    }
    assert_eq!(out.len(), 384);
    out
}

fn jaccard(a: &str, b: &str) -> f64 {
    let sa: BTreeSet<String> = lexical_tokens(a).into_iter().collect();
    let sb: BTreeSet<String> = lexical_tokens(b).into_iter().collect();
    let inter = sa.intersection(&sb).count() as f64;
    let union = sa.union(&sb).count() as f64;
    if union == 0.0 { 1.0 } else { inter / union }
}

fn dice_multiset(a: &str, b: &str) -> f64 {
    let (ta, tb) = (lexical_tokens(a), lexical_tokens(b));
    let (mut ca, mut cb) = (
        BTreeMap::<String, usize>::new(),
        BTreeMap::<String, usize>::new(),
    );
    for t in &ta {
        *ca.entry(t.clone()).or_default() += 1;
    }
    for t in &tb {
        *cb.entry(t.clone()).or_default() += 1;
    }
    let inter: usize = ca
        .iter()
        .map(|(k, v)| (*v).min(*cb.get(k).unwrap_or(&0)))
        .sum();
    (2.0 * inter as f64) / ((ta.len() + tb.len()).max(1) as f64)
}

pub fn score_x17_lexical_baselines(probes: &[X17FreshProbe]) -> X17LexicalScores {
    let mut s = X17LexicalScores {
        total_roots: probes.len(),
        equal_bag_roots: probes.iter().filter(|p| p.equal_bag).count(),
        jaccard_correct: 0,
        jaccard_ties: 0,
        jaccard_wrong: 0,
        dice_correct: 0,
        dice_ties: 0,
        dice_wrong: 0,
    };
    for p in probes {
        let (je, jn) = (
            jaccard(&p.anchor_rust, &p.equiv_rust),
            jaccard(&p.anchor_rust, &p.near_miss_rust),
        );
        if (je - jn).abs() <= 1e-12 {
            s.jaccard_ties += 1;
        } else if je > jn {
            s.jaccard_correct += 1;
        } else {
            s.jaccard_wrong += 1;
        }

        let (de, dn) = (
            dice_multiset(&p.anchor_rust, &p.equiv_rust),
            dice_multiset(&p.anchor_rust, &p.near_miss_rust),
        );
        if (de - dn).abs() <= 1e-12 {
            s.dice_ties += 1;
        } else if de > dn {
            s.dice_correct += 1;
        } else {
            s.dice_wrong += 1;
        }
    }
    s
}
