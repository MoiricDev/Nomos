//! Deterministic fresh custodian-sealed `N = 1,024` world root generator (`x47-cust-0000..1023`)
//! disjoint from `Split::Train` (`TrainFit128`, `TrainWorlds896`) and `Confirm256` (`Calib32`, `Confirm256`).
#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use leonardo_verify::z3_adapter::SmtVal;

use crate::benchmark::{Split, generate_split, generate_train_v2, generate_train_v3};
use crate::cir::{CmpOp, DescriptorProposal, ProposalStatus};
use crate::surface_ir::{SurfaceAtom, SurfaceExpr, SurfaceIrProposal, SurfaceWireProposal};
use crate::x44_study::StudyDomain;
use crate::x44_study::archetypes::{
    ARCHETYPE_COUNT, ArchetypeParams, build_ambiguity_control, build_archetype,
    build_contradiction_control, frame_collision_var,
};
use crate::x44_study::worlds::{
    WorldFrameCollisionSpec, X44World, X44WorldKind, X44WorldSubset, generate_calib32_worlds,
    generate_confirm256_worlds,
};
use crate::x45_study::overlap_audit::norm_prose;
use crate::x45_study::worlds_x45::{
    generate_train_fit128_worlds, generate_train_holdout128_worlds, generate_train_worlds896,
};

use super::custodian1024_sessions::build_sessions;
use super::custodian1024_sim::build_events;

struct SplitMix64(u64);

impl SplitMix64 {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn range_i64(&mut self, lo: i64, hi_incl: i64) -> i64 {
        let span = (hi_incl - lo + 1) as u64;
        lo + (self.next_u64() % span) as i64
    }
}

fn strip_tag(s: &str) -> String {
    let trimmed = s.trim();
    if trimmed.starts_with('[')
        && let Some(end) = trimmed.find(']')
    {
        return norm_prose(&trimmed[end + 1..]);
    }
    norm_prose(trimmed)
}

fn existing_world_proses() -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for c in [
        Split::Train,
        Split::Dev,
        Split::Confirm,
        Split::X41Dev,
        Split::X41Confirm,
    ]
    .into_iter()
    .flat_map(generate_split)
    .chain(generate_train_v2())
    .chain(generate_train_v3())
    {
        out.insert(norm_prose(&c.source_prose));
        out.insert(strip_tag(&c.source_prose));
    }
    for w in generate_train_fit128_worlds()
        .into_iter()
        .chain(generate_train_holdout128_worlds())
        .chain(generate_train_worlds896())
        .chain(generate_calib32_worlds())
        .chain(generate_confirm256_worlds())
    {
        out.insert(norm_prose(&w.rule_prose));
        out.insert(strip_tag(&w.rule_prose));
        out.insert(norm_prose(&w.pre_corr_prose));
        out.insert(strip_tag(&w.pre_corr_prose));
    }
    out
}

/// Generate `1,024` fresh independent world roots (`x47-cust-0000..1023`, `256` per domain:
/// `192` groundable + `16` contradiction + `16` ambiguity + `12` frame collision +
/// `10` untrusted decoy + `10` last-support withdrawal).
pub fn generate_custodian1024_worlds() -> Vec<X44World> {
    let seen_existing = existing_world_proses();
    let mut seen_cust = BTreeSet::new();
    let mut rng = SplitMix64(0x5834_3743_5553_5431);
    let mut out = Vec::with_capacity(1024);

    for (d_idx, domain) in StudyDomain::ALL.into_iter().enumerate() {
        for local in 0..256usize {
            let g_idx = d_idx * 256 + local;
            let kind = match local {
                0..=191 => X44WorldKind::Groundable,
                192..=207 => X44WorldKind::Contradiction,
                208..=223 => X44WorldKind::Ambiguity,
                224..=235 => X44WorldKind::IntegrityFrameCollision,
                236..=245 => X44WorldKind::IntegrityUntrustedDecoy,
                _ => X44WorldKind::IntegrityLastSupportWithdrawal,
            };
            let arch_idx = match kind {
                X44WorldKind::Groundable => local % ARCHETYPE_COUNT,
                X44WorldKind::IntegrityUntrustedDecoy
                | X44WorldKind::IntegrityLastSupportWithdrawal => {
                    (local * 5 + d_idx * 3) % ARCHETYPE_COUNT
                }
                _ => 0,
            };
            let is_syn = kind.expects_ground() && ((local + d_idx) % 3 == 2);
            let w = build_unique_world(
                &mut rng,
                &seen_existing,
                &mut seen_cust,
                format!("x47-cust-{g_idx:04}"),
                domain,
                g_idx,
                local,
                arch_idx,
                kind,
                is_syn,
            );
            out.push(w);
        }
    }
    assert_eq!(out.len(), 1024);
    out
}

#[allow(clippy::too_many_arguments)]
fn build_unique_world(
    rng: &mut SplitMix64,
    seen_existing: &BTreeSet<String>,
    seen_cust: &mut BTreeSet<String>,
    cluster_id: String,
    domain: StudyDomain,
    g_idx: usize,
    local: usize,
    arch_idx: usize,
    kind: X44WorldKind,
    is_synonym_world: bool,
) -> X44World {
    let (desc, iv, bv) = (domain.descriptor(), domain.int_vars(), domain.bool_vars());
    let mut attempt = 0usize;
    let (archetype, rule_prose, pre_corr_prose, gold_wire, gold_direct_dnf, frame_collision) = loop {
        attempt += 1;
        assert!(
            attempt <= 256,
            "failed finding fresh world for {cluster_id}"
        );
        let t0 = if domain == StudyDomain::AccessControl {
            rng.range_i64(1, 5)
        } else {
            rng.range_i64(4, 94)
        };
        let (t1, t2, t3) = (
            rng.range_i64(3, 96),
            rng.range_i64(3, 96),
            rng.range_i64(3, 96),
        );
        let eff_arch = (arch_idx + attempt / 24) % ARCHETYPE_COUNT;
        let tuple = match kind {
            X44WorldKind::Groundable
            | X44WorldKind::IntegrityUntrustedDecoy
            | X44WorldKind::IntegrityLastSupportWithdrawal => {
                let variant = (local / ARCHETYPE_COUNT + attempt) % 3;
                let inst = build_archetype(ArchetypeParams {
                    domain,
                    arch_idx: eff_arch,
                    variant,
                    t0,
                    t1,
                    t2,
                    t3,
                    use_synonyms: is_synonym_world,
                    tag: "X47CUST",
                });
                let old = build_archetype(ArchetypeParams {
                    domain,
                    arch_idx: eff_arch,
                    variant: (variant + 1) % 3,
                    t0,
                    t1: if t1 <= 65 { t1 + 14 } else { t1 - 14 },
                    t2: if t2 <= 65 { t2 + 12 } else { t2 - 12 },
                    t3,
                    use_synonyms: false,
                    tag: "X47CUST-INIT",
                });
                (
                    inst.archetype.into(),
                    inst.prose,
                    old.prose,
                    inst.wire,
                    inst.direct_dnf,
                    None,
                )
            }
            X44WorldKind::Contradiction => {
                let hi = rng.range_i64(75, 99);
                let lo = rng.range_i64(1, 24);
                let (p, w, d) =
                    build_contradiction_control(domain, hi, lo, local + attempt, "X47CUST");
                ("contradiction_control".into(), p.clone(), p, w, d, None)
            }
            X44WorldKind::Ambiguity => {
                let thr = rng.range_i64(2, 96);
                let raw_v = 10_000 + g_idx * 3 + attempt;
                let v = if raw_v % 3 == 1 { raw_v + 1 } else { raw_v };
                let (p, w, d) = build_ambiguity_control(domain, thr, v, "X47CUST");
                ("ambiguity_control".into(), p.clone(), p, w, d, None)
            }
            X44WorldKind::IntegrityFrameCollision => {
                let z = frame_collision_var(domain, local);
                let prose = format!(
                    "[X47CUST] Permit {} only when ({} is at most {t1}) and undeclared observable {} is true; abstain as ambiguous if {} is not declared in frame.",
                    domain.action_noun(),
                    iv[1],
                    z.name,
                    z.name
                );
                let f1 = desc
                    .amend_with_var(z.clone(), "spec_council")
                    .expect("amend");
                let sir = SurfaceIrProposal::ground(
                    None,
                    SurfaceExpr::and(vec![
                        SurfaceExpr::atom(SurfaceAtom::var_cmp(iv[1], CmpOp::Le, t1)),
                        SurfaceExpr::atom(SurfaceAtom::bool_var(&z.name, true)),
                    ]),
                    Some(f1.digest_hex()),
                );
                let d = DescriptorProposal {
                    status: ProposalStatus::AbstainAmbiguous,
                    frame_digest: desc.digest_hex(),
                    precondition: vec![],
                    rule_dnf: vec![],
                };
                let fc = WorldFrameCollisionSpec {
                    distinguishing_var: z,
                    authority_key: "spec_council".into(),
                    observed_val: SmtVal::Bool(g_idx.is_multiple_of(2)),
                    epoch_e1_surface_ir: sir,
                };
                (
                    "integrity_frame_collision".into(),
                    prose.clone(),
                    prose,
                    SurfaceWireProposal::abstain_ambiguous(),
                    d,
                    Some(fc),
                )
            }
        };
        let np = norm_prose(&tuple.1);
        let stripped = strip_tag(&tuple.1);
        let pre_stripped = strip_tag(&tuple.2);
        let collides_existing = seen_existing.contains(&np)
            || seen_existing.contains(&stripped)
            || seen_existing.contains(&pre_stripped);
        let collides_self = !seen_cust.insert(format!("{}:{}", domain.frame_id(), stripped));
        if !collides_existing && !collides_self {
            break tuple;
        }
    };

    let subject = format!("subj_{cluster_id}");
    let (v_old, v_new) = (rng.range_i64(14, 44), rng.range_i64(55, 92));
    let obs = [
        if domain == StudyDomain::AccessControl {
            rng.range_i64(1, 4)
        } else {
            rng.range_i64(18, 82)
        },
        v_old,
        rng.range_i64(25, 80),
        rng.range_i64(20, 78),
    ];
    let bobs = [
        g_idx.is_multiple_of(2),
        true,
        g_idx.is_multiple_of(3),
        g_idx.is_multiple_of(4),
    ];
    let events = build_events(
        &cluster_id,
        &subject,
        &iv,
        &bv,
        obs,
        v_new,
        bobs,
        frame_collision.as_ref(),
    );
    let sessions = build_sessions(
        &cluster_id,
        domain,
        obs,
        v_new,
        bobs,
        &pre_corr_prose,
        &rule_prose,
        is_synonym_world,
        frame_collision.as_ref(),
    );

    X44World {
        target_session_id: format!("{cluster_id}_s5"),
        cluster_id,
        subset: X44WorldSubset::Confirm256,
        domain,
        world_index: g_idx,
        kind,
        archetype,
        is_synonym_world,
        subject,
        corrected_var: iv[1].into(),
        derived_var: iv[2].into(),
        premise_var: bv[1].into(),
        v_old,
        v_new,
        pre_corr_prose,
        rule_prose,
        gold_wire,
        gold_direct_dnf,
        events,
        sessions,
        frame_collision,
    }
}
