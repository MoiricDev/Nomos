//! Persistent pooled Z3 SMT-LIB2 worker (`-t:<ms>` per-query soft timeout)
//! with `(push 1)` / `(pop 1)` domain caching and independent Rust replay.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use leonardo_core::{
    ContentDigest, DiffClass, DirectionOutcome, FrameVersion, SpecDiffReport, ViolationKind,
    ViolationReport, classify_diff_outcomes,
};

use crate::z3_adapter::{SmtSpec, SmtVal, SmtVar, Z3Adapter, hash_str, parse_get_value, sort_str};
use crate::{VerifyError, VerifyResult};

const SENTINEL: &str = "VIOLET_END";

pub type DiffWithModels = (
    SpecDiffReport,
    Option<BTreeMap<String, SmtVal>>,
    Option<BTreeMap<String, SmtVal>>,
);

/// Persistent `z3 -smt2 -in` session pre-loaded with fixed `public_vars` and `domain_expr`.
pub struct Z3Session {
    binary: PathBuf,
    timeout_ms: u32,
    public_vars: Vec<SmtVar>,
    domain_expr: String,
    domain_inhabited: bool,
    child: Option<Child>,
    stdin: Option<BufWriter<ChildStdin>>,
    stdout: Option<BufReader<ChildStdout>>,
}

impl Z3Session {
    /// Spawns a persistent Z3 session over `public_vars` constrained by `domain_expr`.
    pub fn new(
        binary: PathBuf,
        timeout_ms: u32,
        public_vars: Vec<SmtVar>,
        domain_expr: impl Into<String>,
    ) -> VerifyResult<Self> {
        let mut sess = Self {
            binary,
            timeout_ms: timeout_ms.max(100),
            public_vars,
            domain_expr: domain_expr.into(),
            domain_inhabited: false,
            child: None,
            stdin: None,
            stdout: None,
        };
        sess.restart()?;
        Ok(sess)
    }

    /// Spawns a default `/usr/bin/z3` session with a `2_000 ms` per-query timeout.
    pub fn verify_default(
        public_vars: Vec<SmtVar>,
        domain_expr: impl Into<String>,
    ) -> VerifyResult<Self> {
        Self::new(PathBuf::from("/usr/bin/z3"), 2_000, public_vars, domain_expr)
    }

    fn restart(&mut self) -> VerifyResult<()> {
        self.kill_child();
        let mut child = Command::new(&self.binary)
            .arg("-smt2")
            .arg("-in")
            .arg(format!("-t:{}", self.timeout_ms))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| VerifyError::ExternalTool(format!("failed to launch z3 session: {e}")))?;

        let raw_in = child
            .stdin
            .take()
            .ok_or_else(|| VerifyError::ExternalTool("z3 session missing stdin".into()))?;
        let raw_out = child
            .stdout
            .take()
            .ok_or_else(|| VerifyError::ExternalTool("z3 session missing stdout".into()))?;

        self.child = Some(child);
        self.stdin = Some(BufWriter::new(raw_in));
        self.stdout = Some(BufReader::new(raw_out));

        let mut init = String::new();
        for v in &self.public_vars {
            init.push_str(&format!("(declare-const {} {})\n", v.name, sort_str(v.sort)));
        }
        init.push_str(&format!(
            "(assert {})\n(check-sat)\n(echo \"{SENTINEL}\")\n",
            self.domain_expr
        ));
        let lines = self.transact_raw(&init)?;
        self.domain_inhabited = match lines.first().map(|s| s.trim()) {
            Some("sat") => true,
            Some("unsat") => false,
            other => {
                self.kill_child();
                return Err(VerifyError::ExternalTool(format!(
                    "unexpected z3 domain init status: {other:?}"
                )));
            }
        };
        Ok(())
    }

    fn kill_child(&mut self) {
        self.stdin.take();
        self.stdout.take();
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }

    fn transact_raw(&mut self, commands: &str) -> VerifyResult<Vec<String>> {
        let stdin = self
            .stdin
            .as_mut()
            .ok_or_else(|| VerifyError::ExternalTool("z3 session stdin closed".into()))?;
        stdin
            .write_all(commands.as_bytes())
            .and_then(|_| stdin.flush())
            .map_err(|e| VerifyError::ExternalTool(format!("z3 session write failed: {e}")))?;

        let stdout = self
            .stdout
            .as_mut()
            .ok_or_else(|| VerifyError::ExternalTool("z3 session stdout closed".into()))?;
        let mut lines = Vec::new();
        loop {
            let mut line = String::new();
            let n = stdout
                .read_line(&mut line)
                .map_err(|e| VerifyError::ExternalTool(format!("z3 session read failed: {e}")))?;
            if n == 0 {
                return Err(VerifyError::ExternalTool("z3 session unexpected EOF".into()));
            }
            let trimmed = line.trim();
            if trimmed == SENTINEL {
                break;
            }
            if !trimmed.is_empty() {
                lines.push(trimmed.to_string());
            }
        }
        Ok(lines)
    }

    fn transact_with_retry(&mut self, commands: &str) -> VerifyResult<Vec<String>> {
        match self.transact_raw(commands) {
            Ok(v) => Ok(v),
            Err(first_err) => {
                self.restart()?;
                self.transact_raw(commands).map_err(|_| first_err)
            }
        }
    }

    fn adapter(&self) -> Z3Adapter {
        Z3Adapter {
            binary: self.binary.clone(),
            timeout_ms: self.timeout_ms,
        }
    }

    fn pop_scope(&mut self) -> VerifyResult<()> {
        if let Err(e) = self.transact_raw(&format!("(pop 1)\n(echo \"{SENTINEL}\")\n")) {
            let _ = self.restart();
            return Err(e);
        }
        Ok(())
    }

    /// Check satisfiability of `(domain_expr /\ expr)` on the pooled session.
    pub fn check_reachable(&mut self, expr: &str) -> VerifyResult<bool> {
        let cmd = format!("(push 1)\n(assert {expr})\n(check-sat)\n(pop 1)\n(echo \"{SENTINEL}\")\n");
        let lines = self.transact_with_retry(&cmd)?;
        match lines.first().map(|s| s.as_str()) {
            Some("sat") => Ok(true),
            Some("unsat") => Ok(false),
            Some("unknown") => Err(VerifyError::ExternalTool("z3 session returned unknown".into())),
            other => Err(VerifyError::ExternalTool(format!("unexpected z3 check_reachable: {other:?}"))),
        }
    }

    /// Execute `Q+` and `Q-` SMT2 checks inside `(push 1)/(pop 1)` on the pre-loaded domain `D(u)`,
    /// returning `(report, q_plus_model, q_minus_model)` after independent Rust replay.
    pub fn verify_diff_with_models<FD, FO, FN>(
        &mut self,
        version: FrameVersion,
        spec_pair: (ContentDigest, ContentDigest),
        spec: &SmtSpec,
        eval_d: FD,
        eval_o: FO,
        eval_n: FN,
    ) -> VerifyResult<DiffWithModels>
    where
        FD: Fn(&BTreeMap<String, SmtVal>) -> bool,
        FO: Fn(&BTreeMap<String, SmtVal>) -> bool,
        FN: Fn(&BTreeMap<String, SmtVal>) -> bool,
    {
        if !spec.aux_decls.trim().is_empty() || spec.domain_expr != self.domain_expr {
            let rep = self.adapter().verify_diff(version, spec_pair, spec, eval_d, eval_o, eval_n)?;
            return Ok((rep, None, None));
        }
        let qp_script = self.adapter().build_diff_script(spec, true);
        let qm_script = self.adapter().build_diff_script(spec, false);
        let (q_plus, m_plus) = self.run_direction(spec, true, &qp_script, &eval_d, &eval_o, &eval_n)?;
        let (q_minus, m_minus) = self.run_direction(spec, false, &qm_script, &eval_d, &eval_o, &eval_n)?;
        let diff_class = classify_diff_outcomes(q_plus.as_query_outcome(), q_minus.as_query_outcome());
        let decision = if !self.domain_inhabited {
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
        let (old_spec_root, new_spec_root) = spec_pair;
        Ok((
            SpecDiffReport {
                version, old_spec_root, new_spec_root,
                domain_digest: hash_str(&spec.domain_expr),
                q_plus_query_digest: hash_str(&qp_script),
                q_minus_query_digest: hash_str(&qm_script),
                q_plus, q_minus, diff_class,
                non_vacuous: self.domain_inhabited,
                required_inputs_inhabited: self.domain_inhabited,
                compatibility_impact: format!("{diff_class:?}"),
                reviewer_decision: decision.into(),
            },
            m_plus, m_minus,
        ))
    }

    /// Execute `Q+` and `Q-` SMT2 checks inside `(push 1)/(pop 1)` on the pre-loaded domain `D(u)`.
    pub fn verify_diff_on_domain<FD, FO, FN>(
        &mut self,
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
        Ok(self.verify_diff_with_models(version, spec_pair, spec, eval_d, eval_o, eval_n)?.0)
    }

    fn run_direction<FD, FO, FN>(
        &mut self,
        spec: &SmtSpec,
        newly_admitted: bool,
        canonical_script: &str,
        eval_d: &FD,
        eval_o: &FO,
        eval_n: &FN,
    ) -> VerifyResult<(DirectionOutcome, Option<BTreeMap<String, SmtVal>>)>
    where
        FD: Fn(&BTreeMap<String, SmtVal>) -> bool,
        FO: Fn(&BTreeMap<String, SmtVal>) -> bool,
        FN: Fn(&BTreeMap<String, SmtVal>) -> bool,
    {
        let diff_assert = if newly_admitted {
            format!("(and {} (not {}))", spec.new_expr, spec.old_expr)
        } else {
            format!("(and {} (not {}))", spec.old_expr, spec.new_expr)
        };
        let push_cmd = format!("(push 1)\n(assert {diff_assert})\n(check-sat)\n(echo \"{SENTINEL}\")\n");
        let status_lines = self.transact_with_retry(&push_cmd)?;
        match status_lines.first().map(|s| s.as_str()).unwrap_or("") {
            "unsat" => {
                self.pop_scope()?;
                Ok((DirectionOutcome::CheckedUnsat { proof_digest: hash_str(canonical_script) }, None))
            }
            "sat" => {
                let model = self.fetch_model_and_pop()?;
                let ok = if newly_admitted {
                    eval_d(&model) && eval_n(&model) && !eval_o(&model)
                } else {
                    eval_d(&model) && eval_o(&model) && !eval_n(&model)
                };
                if !ok {
                    return Err(VerifyError::Violation(ViolationReport {
                        kind: ViolationKind::CounterexampleWitness,
                        message: "Z3Session SAT witness failed independent Rust replay".into(),
                        offending_node: None,
                        witness_payload: None,
                    }));
                }
                Ok((DirectionOutcome::ReplayedSat { witness: format!("{model:?}").into_bytes() }, Some(model)))
            }
            "unknown" => {
                self.pop_scope()?;
                Ok((DirectionOutcome::Unknown { reason: "z3 returned unknown".into() }, None))
            }
            other => {
                let _ = self.restart();
                Err(VerifyError::ExternalTool(format!("unexpected z3 session diff status: {other}")))
            }
        }
    }

    fn fetch_model_and_pop(&mut self) -> VerifyResult<BTreeMap<String, SmtVal>> {
        if self.public_vars.is_empty() {
            self.pop_scope()?;
            return Ok(BTreeMap::new());
        }
        let names: Vec<&str> = self.public_vars.iter().map(|v| v.name.as_str()).collect();
        let gv_cmd = format!("(get-value ({}))\n(pop 1)\n(echo \"{SENTINEL}\")\n", names.join(" "));
        let gv_lines = match self.transact_raw(&gv_cmd) {
            Ok(v) => v,
            Err(e) => {
                let _ = self.restart();
                return Err(e);
            }
        };
        parse_get_value(&gv_lines.join(" "), &self.public_vars)
    }
}

impl Drop for Z3Session {
    fn drop(&mut self) {
        self.kill_child();
    }
}
