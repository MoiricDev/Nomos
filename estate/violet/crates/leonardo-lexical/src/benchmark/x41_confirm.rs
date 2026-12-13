//! Fresh Study X-41 `confirm` (`96` primary rewrite roots across 24 archetypes x 4 + `24` controls).

use crate::cir::{CirAtom, CmpOp, VarName};

use super::x41_controls::{BOOLS, Prop, X41CtrlConfig, push_x41_controls};
use super::x41_dev::{RewriteArchetypeInput, synthesize_archetype};
use super::{BenchmarkCluster, Rng, Split, Stratum, spec_digest};

pub fn generate_x41_confirm() -> Vec<BenchmarkCluster> {
    let domains: &[&str] = &[
        "Port Crane Safety Rule",
        "Reactor Coolant Interlock",
        "Cargo Airframe Gate",
        "Bioreactor Sterility Policy",
        "Autonomous Haulage Control",
        "Grid Substation Breaker Rule",
        "Wind Turbine Pitch Guard",
        "Pipeline Pressure Policy",
    ];
    let risk_v = [14, 23, 32, 38, 44, 47, 55, 61, 67, 72, 76, 83];
    let load_v = [21, 27, 36, 43, 49, 56, 65, 73, 77, 85, 89, 94];
    let quota_v = [16, 21, 28, 36, 44, 48, 56, 62, 70, 76, 83, 92];
    let int_vars = [VarName::RiskScore, VarName::LoadPct, VarName::QuotaUsed];
    let ops = [CmpOp::Lt, CmpOp::Le, CmpOp::Gt, CmpOp::Ge];
    let mut rng = Rng::new(0x5841_FFFF_0002_C0AF);
    let mut clusters = Vec::with_capacity(120);

    for arch in 0..24 {
        for rep in 0..4 {
            let root_idx = arch * 4 + rep + 1;
            let cid = format!("x41-confirm-rew-{root_idx:02}");
            let dom = domains[(arch + rep * 3) % domains.len()].to_string();
            let rv = risk_v[(arch * 5 + rep * 3) % risk_v.len()];
            let lv = load_v[(arch * 7 + rep * 2) % load_v.len()];
            let qv = quota_v[(arch * 3 + rep * 5) % quota_v.len()];
            let rol = ((arch + rep) % 4 + 1) as i64;
            let b1 = BOOLS[(arch + rep) % 4];
            let b2 = BOOLS[(arch + rep + 1) % 4];
            let b3 = BOOLS[(arch + rep + 2) % 4];

            let (lo1, hi1, iv1, iv2) = match rep {
                0 => (14, 55, VarName::RiskScore, VarName::LoadPct),
                1 => (21, 73, VarName::LoadPct, VarName::QuotaUsed),
                2 => (28, 76, VarName::QuotaUsed, VarName::RiskScore),
                _ => (32, 83, VarName::RiskScore, VarName::QuotaUsed),
            };
            let op_r = ops[rep % 4];
            let op_l = ops[(rep + 1) % 4];
            let op_q = ops[(rep + 2) % 4];

            let (p1_a, p2_a, p3_a, p4_a) = match rep {
                0 => (
                    CirAtom::new(VarName::RiskScore, op_r, rv),
                    CirAtom::new(VarName::LoadPct, op_l, lv),
                    CirAtom::new(VarName::QuotaUsed, op_q, qv),
                    CirAtom::bool_is(b1, true),
                ),
                1 => (
                    CirAtom::new(VarName::LoadPct, op_l, lv),
                    CirAtom::bool_is(b1, false),
                    CirAtom::new(VarName::RiskScore, op_r, rv),
                    CirAtom::new(VarName::QuotaUsed, op_q, qv),
                ),
                2 => (
                    CirAtom::new(VarName::QuotaUsed, op_q, qv),
                    CirAtom::new(VarName::RoleLevel, CmpOp::Ge, rol),
                    CirAtom::bool_is(b1, true),
                    CirAtom::new(VarName::RiskScore, op_r, rv),
                ),
                _ => (
                    CirAtom::bool_is(b1, false),
                    CirAtom::new(VarName::QuotaUsed, op_q, qv),
                    CirAtom::new(VarName::LoadPct, op_l, lv),
                    CirAtom::new(VarName::RoleLevel, CmpOp::Le, rol),
                ),
            };
            let pv = int_vars[(arch + rep) % int_vars.len()];
            let p_val = match pv {
                VarName::RiskScore => rv,
                VarName::LoadPct => lv,
                _ => qv,
            };
            let inp = RewriteArchetypeInput {
                p1: Prop::from_atom(p1_a, arch + rep),
                p2: Prop::from_atom(p2_a, arch + rep + 1),
                p3: Prop::from_atom(p3_a, arch + rep + 2),
                p4: Prop::from_atom(p4_a, arch + rep + 3),
                g1: Prop::from_atom(CirAtom::bool_is(b2, rep % 2 == 0), rep),
                g2: Prop::from_atom(CirAtom::bool_is(b3, rep < 2), rep + 1),
                int_v1: iv1,
                lo1,
                hi1,
                int_v2: iv2,
                rev_a: CirAtom::new(VarName::RiskScore, if rep % 2 == 0 { CmpOp::Gt } else { CmpOp::Le }, rv),
                rev_b: CirAtom::new(VarName::QuotaUsed, if rep < 2 { CmpOp::Lt } else { CmpOp::Ge }, qv),
                punct_var: if rep % 2 == 0 { VarName::RoleLevel } else { pv },
                punct_val: if rep % 2 == 0 { rol } else { p_val },
            };
            let (prose, gold) = synthesize_archetype(arch, &inp, arch + rep);
            let digest = spec_digest(&cid, &dom, &prose);
            clusters.push(BenchmarkCluster {
                cluster_id: cid,
                split: Split::X41Confirm,
                stratum: Stratum::EquivalentRewrite,
                domain_context: dom,
                source_prose: prose,
                spec_frame_digest: digest,
                gold,
                ambiguity_pair: None,
            });
        }
    }

    push_x41_controls(
        &X41CtrlConfig {
            split: Split::X41Confirm,
            prefix: "x41-confirm",
            domains,
            vague_adj: &["lightweight", "nominal", "negligible", "subdued", "restrained", "trivial"],
            risk_pairs: &[(14, 55), (23, 67), (32, 76), (38, 83)],
            load_pairs: &[(21, 65), (27, 73), (36, 85), (43, 94)],
            quota_pairs: &[(16, 56), (21, 62), (28, 76), (36, 92)],
            role_bounds: &[(1, 3), (2, 4), (1, 4)],
            n_contra: 12,
            n_ambig: 12,
        },
        &mut rng,
        &mut clusters,
    );
    assert_eq!(clusters.len(), 120);
    clusters
}
