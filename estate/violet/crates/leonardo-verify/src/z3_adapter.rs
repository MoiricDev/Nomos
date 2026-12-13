//! Z3 4.16.0 SMT-LIB2 witness adapter with premise reachability and independent Rust replay.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use leonardo_core::{
    ContentDigest, DiffClass, DirectionOutcome, FrameVersion, SpecDiffReport, ViolationKind,
    ViolationReport, canonical::{CANONICAL_ENCODING_VERSION, CanonicalHasher},
    classify_diff_outcomes,
};
use serde::{Deserialize, Serialize};

use crate::{VerifyError, VerifyResult};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SmtSort {
    Int,
    Bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum SmtVal {
    Int(i64),
    Bool(bool),
}

#[derive(Clone, Debug)]
pub struct SmtVar {
    pub name: String,
    pub sort: SmtSort,
}

#[derive(Clone, Debug)]
pub struct SmtSpec {
    pub public_vars: Vec<SmtVar>,
    pub aux_decls: String,
    pub domain_expr: String,
    pub old_expr: String,
    pub new_expr: String,
}

pub struct Z3Adapter {
    pub binary: PathBuf,
    pub timeout_ms: u32,
}

impl Default for Z3Adapter {
    fn default() -> Self {
        Self {
            binary: PathBuf::from("/usr/bin/z3"),
            timeout_ms: 2_000,
        }
    }
}

impl Z3Adapter {
    /// Check whether a premise expression is reachable (satisfiable) so vacuous implications fail.
    pub fn check_premise_reachable(
        &self,
        vars: &[SmtVar],
        premise_expr: &str,
    ) -> VerifyResult<bool> {
        let mut script = String::new();
        for v in vars {
            script.push_str(&format!("(declare-const {} {})\n", v.name, sort_str(v.sort)));
        }
        script.push_str(&format!("(assert {premise_expr})\n(check-sat)\n"));
        let out = self.run_smt2(&script)?;
        let first = out.lines().next().unwrap_or("").trim();
        match first {
            "sat" => Ok(true),
            "unsat" => Ok(false),
            other => Err(VerifyError::ExternalTool(format!("unexpected z3 response: {other}"))),
        }
    }

    /// Execute independent `Q+` and `Q-` SMT2 contexts, verify domain inhabitation, and replay
    /// every returned `sat` model in independent Rust semantics (`eval_d`, `eval_o`, `eval_n`).
    pub fn verify_diff<FD, FO, FN>(
        &self,
        version: FrameVersion,
        spec_pair: (ContentDigest, ContentDigest),
        spec: &SmtSpec,
        eval_d: FD,
        eval_o: FO,
        eval_n: FN,
    ) -> VerifyResult<SpecDiffReport>
    where
        FD: Fn(&BTreeMap<String, SmtVal>) -> bool,
        FO: Fn(&BTreeMap<String, SmtVal>) -> bool,
        FN: Fn(&BTreeMap<String, SmtVal>) -> bool,
    {
        let (old_spec_root, new_spec_root) = spec_pair;
        let non_vacuous = self.check_premise_reachable(&spec.public_vars, &spec.domain_expr)?;
        let qp_script = self.build_diff_script(spec, true);
        let qm_script = self.build_diff_script(spec, false);

        let q_plus = self.run_and_replay(&qp_script, spec, true, &eval_d, &eval_o, &eval_n)?;
        let q_minus = self.run_and_replay(&qm_script, spec, false, &eval_d, &eval_o, &eval_n)?;

        let diff_class =
            classify_diff_outcomes(q_plus.as_query_outcome(), q_minus.as_query_outcome());
        let decision = if !non_vacuous {
            "reject_vacuous_domain"
        } else {
            match diff_class {
                DiffClass::Equivalent => "equivalent",
                DiffClass::StrictRefinement => "strict_refinement",
                DiffClass::StrictRelaxation => "strict_relaxation",
                DiffClass::Incomparable => "incomparable",
                DiffClass::Partial { .. } => "unknown",
            }
        };

        Ok(SpecDiffReport {
            version,
            old_spec_root,
            new_spec_root,
            domain_digest: hash_str(&spec.domain_expr),
            q_plus_query_digest: hash_str(&qp_script),
            q_minus_query_digest: hash_str(&qm_script),
            q_plus,
            q_minus,
            diff_class,
            non_vacuous,
            required_inputs_inhabited: non_vacuous,
            compatibility_impact: format!("{diff_class:?}"),
            reviewer_decision: decision.into(),
        })
    }

    pub(crate) fn build_diff_script(&self, spec: &SmtSpec, newly_admitted: bool) -> String {
        let mut s = String::new();
        for v in &spec.public_vars {
            s.push_str(&format!("(declare-const {} {})\n", v.name, sort_str(v.sort)));
        }
        if !spec.aux_decls.trim().is_empty() {
            s.push_str(&spec.aux_decls);
            s.push('\n');
        }
        if newly_admitted {
            s.push_str(&format!(
                "(assert (and {} {} (not {})))\n",
                spec.domain_expr, spec.new_expr, spec.old_expr
            ));
        } else {
            s.push_str(&format!(
                "(assert (and {} {} (not {})))\n",
                spec.domain_expr, spec.old_expr, spec.new_expr
            ));
        }
        s.push_str("(check-sat)\n");
        if !spec.public_vars.is_empty() {
            let names: Vec<&str> = spec.public_vars.iter().map(|v| v.name.as_str()).collect();
            s.push_str(&format!("(get-value ({}))\n", names.join(" ")));
        }
        s
    }

    fn run_and_replay<FD, FO, FN>(
        &self,
        script: &str,
        spec: &SmtSpec,
        newly_admitted: bool,
        eval_d: &FD,
        eval_o: &FO,
        eval_n: &FN,
    ) -> VerifyResult<DirectionOutcome>
    where
        FD: Fn(&BTreeMap<String, SmtVal>) -> bool,
        FO: Fn(&BTreeMap<String, SmtVal>) -> bool,
        FN: Fn(&BTreeMap<String, SmtVal>) -> bool,
    {
        let stdout = self.run_smt2(script)?;
        let mut lines = stdout.lines();
        let status = lines.next().unwrap_or("").trim();
        match status {
            "unsat" => Ok(DirectionOutcome::CheckedUnsat {
                proof_digest: hash_str(script),
            }),
            "sat" => {
                let rest: String = lines.collect::<Vec<_>>().join(" ");
                let model = parse_get_value(&rest, &spec.public_vars)?;
                let dv = eval_d(&model);
                let ov = eval_o(&model);
                let nv = eval_n(&model);
                let ok = if newly_admitted {
                    dv && nv && !ov
                } else {
                    dv && ov && !nv
                };
                if !ok {
                    return Err(VerifyError::Violation(ViolationReport {
                        kind: ViolationKind::CounterexampleWitness,
                        message: "Z3 SAT witness failed independent Rust replay".into(),
                        offending_node: None,
                        witness_payload: None,
                    }));
                }
                let encoded = format!("{model:?}").into_bytes();
                Ok(DirectionOutcome::ReplayedSat { witness: encoded })
            }
            "unknown" => Ok(DirectionOutcome::Unknown {
                reason: "z3 returned unknown".into(),
            }),
            other => Err(VerifyError::ExternalTool(format!("z3 error output: {other}"))),
        }
    }

    fn run_smt2(&self, script: &str) -> VerifyResult<String> {
        let mut child = Command::new(&self.binary)
            .arg("-smt2")
            .arg("-in")
            .arg(format!("-T:{}", self.timeout_ms.div_ceil(1000).max(1)))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| VerifyError::ExternalTool(format!("failed to launch z3: {e}")))?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(script.as_bytes())
                .map_err(|e| VerifyError::ExternalTool(format!("z3 stdin write failed: {e}")))?;
        }
        let out = child
            .wait_with_output()
            .map_err(|e| VerifyError::ExternalTool(format!("z3 wait failed: {e}")))?;
        let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
        if !out.status.success() && stdout.trim().is_empty() {
            let stderr = String::from_utf8_lossy(&out.stderr);
            return Err(VerifyError::ExternalTool(format!("z3 exited {}: {stderr}", out.status)));
        }
        Ok(stdout)
    }
}

pub(crate) fn sort_str(s: SmtSort) -> &'static str {
    match s {
        SmtSort::Int => "Int",
        SmtSort::Bool => "Bool",
    }
}

pub(crate) fn parse_get_value(raw: &str, vars: &[SmtVar]) -> VerifyResult<BTreeMap<String, SmtVal>> {
    let mut out = BTreeMap::new();
    let norm = raw.replace('(', " ( ").replace(')', " ) ");
    let tokens: Vec<&str> = norm.split_whitespace().collect();
    for var in vars {
        let mut found = None;
        for i in 0..tokens.len() {
            if tokens[i] == var.name
                && i > 0
                && tokens[i - 1] == "("
                && let Some(val) = parse_smt_token_value(&tokens[i + 1..], var.sort)
            {
                found = Some(val);
                break;
            }
        }
        let val = found.ok_or_else(|| {
            VerifyError::ExternalTool(format!("missing Z3 value for public var '{}'", var.name))
        })?;
        out.insert(var.name.clone(), val);
    }
    Ok(out)
}

fn parse_smt_token_value(toks: &[&str], sort: SmtSort) -> Option<SmtVal> {
    match sort {
        SmtSort::Bool => match *toks.first()? {
            "true" => Some(SmtVal::Bool(true)),
            "false" => Some(SmtVal::Bool(false)),
            _ => None,
        },
        SmtSort::Int => {
            if *toks.first()? == "(" && toks.get(1) == Some(&"-") {
                let n: i64 = toks.get(2)?.parse().ok()?;
                Some(SmtVal::Int(-n))
            } else {
                let n: i64 = toks.first()?.parse().ok()?;
                Some(SmtVal::Int(n))
            }
        }
    }
}

pub(crate) fn hash_str(s: &str) -> ContentDigest {
    let mut h = CanonicalHasher::new("leonardo.smt2", CANONICAL_ENCODING_VERSION);
    h.update_str(s);
    h.finish()
}
