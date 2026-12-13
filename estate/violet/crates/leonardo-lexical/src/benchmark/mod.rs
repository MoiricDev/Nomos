//! Deterministic, cluster-disjoint Source-to-CIR Grounding benchmark generator
//! (`64` independent `dev` clusters + `64` disjoint sealed `confirm` clusters).

use leonardo_core::{
    ContentDigest,
    canonical::{CANONICAL_ENCODING_VERSION, CanonicalHasher},
};
use serde::{Deserialize, Serialize};

use crate::cir::CirProposal;

mod ambiguous;
mod boundary;
mod conditional;
mod rewrite_contra;
mod train;
mod train_ctrl;
mod train_v2;
mod train_v2_ctrl;
mod train_v2_phrases;
mod train_v3;
mod x41_confirm;
mod x41_controls;
mod x41_dev;

pub use train_v2_ctrl::generate_train_v2;
pub use train_v3::generate_train_v3;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Split {
    Train,
    Dev,
    Confirm,
    X41Dev,
    X41Confirm,
}

impl Split {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Train => "train",
            Self::Dev => "dev",
            Self::Confirm => "confirm",
            Self::X41Dev => "x41_dev",
            Self::X41Confirm => "x41_confirm",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stratum {
    BoundaryStrictInclusive,
    ConditionalPrecondition,
    EquivalentRewrite,
    ContradictionNegative,
    AmbiguousUnderspecified,
}

impl Stratum {
    pub const ALL: [Stratum; 5] = [
        Stratum::BoundaryStrictInclusive,
        Stratum::ConditionalPrecondition,
        Stratum::EquivalentRewrite,
        Stratum::ContradictionNegative,
        Stratum::AmbiguousUnderspecified,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::BoundaryStrictInclusive => "boundary_strict_inclusive",
            Self::ConditionalPrecondition => "conditional_precondition",
            Self::EquivalentRewrite => "equivalent_rewrite",
            Self::ContradictionNegative => "contradiction_negative",
            Self::AmbiguousUnderspecified => "ambiguous_underspecified",
        }
    }

    pub fn is_groundable(self) -> bool {
        matches!(
            self,
            Self::BoundaryStrictInclusive
                | Self::ConditionalPrecondition
                | Self::EquivalentRewrite
        )
    }
}

/// Strictly public prompt payload exposed to candidate translators (NO gold key, NO stratum).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PublicPromptCase {
    pub cluster_id: String,
    pub split: Split,
    pub domain_context: String,
    pub source_prose: String,
    pub spec_frame_digest: String,
}

/// Complete benchmark cluster including sealed gold ground truth (used ONLY in independent post-freeze scoring).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BenchmarkCluster {
    pub cluster_id: String,
    pub split: Split,
    pub stratum: Stratum,
    pub domain_context: String,
    pub source_prose: String,
    pub spec_frame_digest: String,
    /// Gold CIR proposal for groundable strata, or expected abstention status for negative/ambiguous controls.
    pub gold: CirProposal,
    /// For scope-ambiguity clusters, the two distinct legal parses witnessing ambiguity.
    pub ambiguity_pair: Option<(CirProposal, CirProposal)>,
}

impl BenchmarkCluster {
    pub fn to_public(&self) -> PublicPromptCase {
        PublicPromptCase {
            cluster_id: self.cluster_id.clone(),
            split: self.split,
            domain_context: self.domain_context.clone(),
            source_prose: self.source_prose.clone(),
            spec_frame_digest: self.spec_frame_digest.clone(),
        }
    }
}

/// Deterministic xorshift64* PRNG with split-disjoint seeding.
pub(super) struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed | 1)
    }
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    pub(super) fn pick<'a, T>(&mut self, slice: &'a [T]) -> &'a T {
        let idx = (self.next_u64() as usize) % slice.len();
        &slice[idx]
    }
}

pub(super) fn spec_digest(cluster_id: &str, domain: &str, prose: &str) -> String {
    let mut h = CanonicalHasher::new("leonardo.x35.spec_frame", CANONICAL_ENCODING_VERSION);
    h.update_str(cluster_id);
    h.update_str(domain);
    h.update_str(prose);
    let d: ContentDigest = h.finish();
    d.to_string()
}

/// Generate the exact 64 independent clusters for `dev` or `confirm` (disjoint seeds, contexts, thresholds, phrasings).
pub(super) struct SplitCtx<'a> {
    pub split: Split,
    pub is_confirm: bool,
    pub domains: &'a [&'a str],
    pub risk_vals: &'a [i64],
    pub load_vals: &'a [i64],
    pub quota_vals: &'a [i64],
    pub role_vals: &'a [i64],
}

pub fn generate_split(split: Split) -> Vec<BenchmarkCluster> {
    if split == Split::Train {
        return train_ctrl::generate_train();
    }
    if split == Split::X41Dev {
        return x41_dev::generate_x41_dev();
    }
    if split == Split::X41Confirm {
        return x41_confirm::generate_x41_confirm();
    }
    let mut rng = match split {
        Split::Dev => Rng::new(0x5835_0000_0001_D3E7),
        Split::Confirm => Rng::new(0x5835_FFFF_0002_C0AF),
        Split::Train | Split::X41Dev | Split::X41Confirm => unreachable!(),
    };
    let is_confirm = split == Split::Confirm;

    let domains: &[&str] = if !is_confirm {
        &[
            "API Gateway Policy",
            "Cluster Scheduler Policy",
            "Storage Quota Policy",
            "Auth Elevation Policy",
        ]
    } else {
        &[
            "Clinical Triage Gate",
            "Industrial Safety Interlock",
            "Clearinghouse Risk Guard",
            "Telemetry Firewall Policy",
        ]
    };

    let risk_vals: &[i64] = if !is_confirm {
        &[18, 24, 30, 36, 42, 48, 54, 62]
    } else {
        &[15, 21, 27, 33, 39, 45, 51, 59]
    };
    let load_vals: &[i64] = if !is_confirm {
        &[55, 64, 72, 78, 84, 88]
    } else {
        &[52, 61, 69, 76, 82, 91]
    };
    let quota_vals: &[i64] = if !is_confirm {
        &[45, 58, 66, 74, 82]
    } else {
        &[41, 53, 63, 71, 86]
    };
    let role_vals: &[i64] = &[1, 2, 3, 4];

    let mut clusters = Vec::with_capacity(64);
    let mut idx = 0usize;

    let ctx = SplitCtx { split, is_confirm, domains, risk_vals, load_vals, quota_vals, role_vals };
    boundary::push_boundary(&ctx, &mut rng, &mut idx, &mut clusters);
    conditional::push_conditional(&ctx, &mut rng, &mut idx, &mut clusters);
    rewrite_contra::push_rewrite_and_contra(&ctx, &mut rng, &mut idx, &mut clusters);
    ambiguous::push_ambiguous(&ctx, &mut rng, &mut idx, &mut clusters);

    assert_eq!(clusters.len(), 64);
    clusters
}

/// System prompt shared identically across all 5 neural models (zero gold leakage).
pub fn system_prompt() -> &'static str {
    "You are a formal specification translator. Output ONLY a single compact JSON object matching this exact schema:\n\
{\"status\":\"ground\"|\"abstain_contradiction\"|\"abstain_ambiguous\",\"precondition\":[Atom,...],\"rule_dnf\":[[Atom,...],...]}\n\
Each Atom MUST be {\"var\":\"<name>\",\"op\":\"<op>\",\"val\":<int>}.\n\
Variables:\n\
- Integer: role_level (0..5), risk_score (0..100), load_pct (0..100), quota_used (0..100)\n\
- Boolean (op \"==\" with val 1 for true/enabled/active, val 0 for false/disabled/off): mfa, verified, emergency, sandboxed\n\
Operators: \"<\", \"<=\", \">\", \">=\", \"==\", \"!=\".\n\
Semantics: (AND of precondition atoms) => (OR of rule_dnf AND-clauses).\n\
Rules:\n\
1. For unconditional rules (Allow/Permit/Grant/Approve/Reject/Deny/Block without a separate guard), set \"precondition\":[] and put the allowed condition ONLY in \"rule_dnf\". NEVER duplicate rule_dnf into precondition.\n\
2. For conditional rules (\"For X, require Y\" / \"Whenever X, enforce Y\" / \"If X, then Y\"), put guard X in \"precondition\" and obligation Y in \"rule_dnf\".\n\
3. Translate rejection/prohibition rules into the condition under which a request IS ALLOWED (e.g. \"Reject if quota_used >= 50\" -> precondition:[], rule_dnf:[[{\"var\":\"quota_used\",\"op\":\"<\",\"val\":50}]]).\n\
4. Use \"status\":\"abstain_contradiction\" with empty arrays if the rule states an impossible premise or self-contradiction.\n\
5. Use \"status\":\"abstain_ambiguous\" with empty arrays if the rule has vague thresholds without numbers or unparenthesized \"A or B and C\" / \"A and B or C\" precedence ambiguity.\n\
Output compact single-line JSON only. No markdown fences, no commentary."
}

/// User prompt for one public cluster.
pub fn user_prompt(case: &PublicPromptCase) -> String {
    format!(
        "Domain: {}\nRule: {}\nRespond with the exact CirProposal JSON:",
        case.domain_context, case.source_prose
    )
}
