//! Multi-session log builders for `Custodian1024` worlds (`<= 350` LOC).
#![forbid(unsafe_code)]

use leonardo_verify::bitemporal::longmem_index::RawTurn;

use crate::x44_study::StudyDomain;
use crate::x44_study::worlds::WorldFrameCollisionSpec;

#[allow(clippy::too_many_arguments)]
pub(super) fn build_sessions(
    cid: &str,
    domain: StudyDomain,
    obs: [i64; 4],
    v_new: i64,
    bobs: [bool; 4],
    pre_corr: &str,
    rule: &str,
    is_syn: bool,
    fc: Option<&WorldFrameCollisionSpec>,
) -> Vec<(String, String, Vec<RawTurn>)> {
    let (iv, bv) = (domain.int_vars(), domain.bool_vars());
    let (si, sb) = domain.zero_stem_synonyms();
    let s5_turns = if is_syn {
        vec![
            RawTurn {
                role: "user".into(),
                content: format!(
                    "Erratum amend supersede (valid=5, tx=25, ops_root): {}={} {}={} {}={} {}={} {}={} {}={} {}={} {}={}.",
                    si[0],
                    obs[0],
                    si[1],
                    v_new,
                    si[2],
                    obs[2],
                    si[3],
                    obs[3],
                    sb[0],
                    bobs[0],
                    sb[1],
                    bobs[1],
                    sb[2],
                    bobs[2],
                    sb[3],
                    bobs[3],
                ),
            },
            RawTurn {
                role: "user".into(),
                content: format!("Erratum amend (tx=25): {rule}"),
            },
        ]
    } else {
        vec![
            RawTurn {
                role: "user".into(),
                content: format!(
                    "Authorized correction (valid=5, tx=25, ops_root): {} updated {} -> {}.",
                    iv[1], obs[1], v_new
                ),
            },
            RawTurn {
                role: "user".into(),
                content: format!("Policy correction (tx=25): {rule}"),
            },
        ]
    };
    let s7 = fc.map_or_else(
        || {
            format!(
                "Audit (tx=28): nominal heartbeat for {}.",
                domain.frame_id()
            )
        },
        |f| {
            format!(
                "Audit (tx=28): auxiliary channel {}={:?}.",
                f.distinguishing_var.name, f.observed_val
            )
        },
    );
    let mk = |n: u8, dt: &str, role: &str, content: String| {
        (
            format!("{cid}_s{n}"),
            dt.into(),
            vec![RawTurn {
                role: role.into(),
                content,
            }],
        )
    };
    vec![
        mk(
            1,
            "2026/07/01 (Wed) 09:00",
            "user",
            format!(
                "Initial policy (valid=10, tx=10): {}={}, {}={}, {}={}, {}={}, {}={}, {}={}, {}={}, {}={}. Initial rule: {pre_corr}",
                iv[0],
                obs[0],
                iv[1],
                obs[1],
                iv[2],
                obs[2],
                iv[3],
                obs[3],
                bv[0],
                bobs[0],
                bv[1],
                bobs[1],
                bv[2],
                bobs[2],
                bv[3],
                bobs[3],
            ),
        ),
        mk(
            2,
            "2026/07/02 (Thu) 10:00",
            "assistant",
            format!(
                "Shift log (tx=12): nominal console check on {}.",
                domain.frame_id()
            ),
        ),
        mk(
            3,
            "2026/07/03 (Fri) 11:00",
            "user",
            format!("Support ledger (tx=15): {} derives from {}.", iv[2], bv[1]),
        ),
        mk(
            4,
            "2026/07/04 (Sat) 13:00",
            "assistant",
            "Handoff memo (tx=18): calibration schedule synced.".into(),
        ),
        (
            format!("{cid}_s5"),
            "2026/07/05 (Sun) 14:30".into(),
            s5_turns,
        ),
        mk(
            6,
            "2026/07/06 (Mon) 15:00",
            "assistant",
            format!(
                "Quarantined drill (tx=26, Imagined/untrusted_relay): bogus {} claimed 99.",
                iv[1]
            ),
        ),
        mk(7, "2026/07/07 (Tue) 16:00", "user", s7),
        mk(
            8,
            "2026/07/08 (Wed) 17:00",
            "user",
            format!(
                "Withdrawal log (tx=35): {} revoked; {} support collapsed.",
                bv[1], iv[2]
            ),
        ),
    ]
}
