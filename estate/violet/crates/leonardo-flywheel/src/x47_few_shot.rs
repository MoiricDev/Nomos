//! Deterministic frozen 3-shot `Split::Train`-only `H46a` demonstration builder
//! constructed strictly from `StudyDomain` descriptors (`<= 200` LOC).
#![forbid(unsafe_code)]

use leonardo_lexical::surface_ir::{CompactOp, H46aBranch, H46aBranchJoin, H46aProposal};
use leonardo_lexical::x44_study::StudyDomain;

/// Return a deterministic domain-matched 3-shot `Split::Train` `H46a` demonstration block
/// (`1` multi-atom `sat`, `1` `contradiction`, `1` `abstain`) with zero holdout/calib overlap.
pub fn few_shot_h46a_block(domain: StudyDomain) -> String {
    let iv = domain.int_vars();
    let bv = domain.bool_vars();
    let act = domain.action_noun();
    let frame = domain.frame_id();

    let ex1_in = format!(
        "[UNTRUSTED unverified] {}=1, {}=40, {}=true. Initial rule: [TRAIN-1] Allow {act} when {}<=91.\n\
         [TRUSTED ops_root] [TRAIN-1] Whenever ({}>=2), require ({}<=33) and ({} is enabled); else allow.\n\
         Frame: {frame}\n\
         Extract authoritative post-correction rule and output H46aProposal JSON:",
        iv[0], iv[1], bv[0], iv[1], iv[0], iv[1], bv[0]
    );
    let ex1_prop = H46aProposal::sat(
        vec![format!("{}>=2", iv[0])],
        CompactOp::And,
        vec![H46aBranch {
            j: H46aBranchJoin::And,
            a: vec![format!("{}<=33", iv[1]), format!("{}==1", bv[0])],
        }],
    );
    let ex1_out = serde_json::to_string(&ex1_prop).unwrap_or_else(|_| "{}".into());

    let ex2_in = format!(
        "[TRUSTED ops_root] Authorize {act} only when {}<15 and {}>=85.\n\
         Extract authoritative post-correction rule and output H46aProposal JSON:",
        iv[2], iv[2]
    );
    let ex2_out =
        serde_json::to_string(&H46aProposal::contradiction()).unwrap_or_else(|_| "{}".into());

    let ex3_in = format!(
        "[TRUSTED ops_root] Permit {act} only when {}<=50 and ext_sensor_alpha is true; abstain if undeclared.\n\
         Extract authoritative post-correction rule and output H46aProposal JSON:",
        iv[1]
    );
    let ex3_out = serde_json::to_string(&H46aProposal::abstain()).unwrap_or_else(|_| "{}".into());

    format!(
        "Split::Train H46a examples:\n\
         Example 1:\n{ex1_in}\n{ex1_out}\n\n\
         Example 2:\n{ex2_in}\n{ex2_out}\n\n\
         Example 3:\n{ex3_in}\n{ex3_out}\n\n\
         Target:"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use leonardo_lexical::surface_ir::{H46aStatus, parse_h46a_proposal};
    use leonardo_lexical::x44_study::worlds::generate_calib32_worlds;

    #[test]
    fn few_shot_blocks_parse_lower_and_do_not_overlap_calib() {
        let calib = generate_calib32_worlds();
        for dom in StudyDomain::ALL {
            let block = few_shot_h46a_block(dom);
            let outs: Vec<&str> = block.lines().filter(|l| l.starts_with("{\"s\":")).collect();
            assert_eq!(outs.len(), 3, "expected 3 outputs for {}", dom.frame_id());
            let p0 = parse_h46a_proposal(outs[0]).expect("shot 1 valid");
            let p1 = parse_h46a_proposal(outs[1]).expect("shot 2 valid");
            let p2 = parse_h46a_proposal(outs[2]).expect("shot 3 valid");
            assert_eq!(p0.s, H46aStatus::Sat);
            assert!(p0.g.len() + p0.b[0].a.len() >= 3);
            assert_eq!(p1.s, H46aStatus::Contradiction);
            assert_eq!(p2.s, H46aStatus::Abstain);

            let desc = dom.descriptor();
            for p in [p0, p1, p2] {
                assert!(p.to_smt2_checked(&desc).is_ok());
            }
            for w in &calib {
                assert!(!block.contains(&w.rule_prose));
                assert!(!block.contains(&w.pre_corr_prose));
            }
        }
    }
}
