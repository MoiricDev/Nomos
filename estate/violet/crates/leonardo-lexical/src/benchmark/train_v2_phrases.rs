//! Rich operational-rule linguistic paraphrase helpers for Study X-39 `Split::Train` v2.

use crate::cir::VarName;

pub(super) struct TrainV2Pools<'a> {
    pub domains: &'a [&'a str],
    pub risk_vals: &'a [i64],
    pub load_vals: &'a [i64],
    pub quota_vals: &'a [i64],
    pub role_vals: &'a [i64],
}

pub(super) fn lt_p(i: usize, v: i64) -> String {
    match i % 10 {
        0 => format!("is strictly below {v}"),
        1 => format!("is strictly under {v}"),
        2 => format!("is less than {v}"),
        3 => format!("remains below {v}"),
        4 => format!("stays under {v}"),
        5 => format!("falls below {v}"),
        6 => format!("< {v}"),
        7 => format!("is strictly less than {v}"),
        8 => format!("stays strictly under {v}"),
        _ => format!("is below {v}"),
    }
}

pub(super) fn le_p(i: usize, v: i64) -> String {
    match i % 10 {
        0 => format!("is at most {v}"),
        1 => format!("is no more than {v}"),
        2 => format!("does not exceed {v}"),
        3 => format!("is capped at {v} inclusive"),
        4 => format!("is no greater than {v}"),
        5 => format!("is at or below {v}"),
        6 => format!("<= {v}"),
        7 => format!("is up to {v} inclusive"),
        8 => format!("never exceeds {v}"),
        _ => format!("remains at or below {v}"),
    }
}

pub(super) fn gt_p(i: usize, v: i64) -> String {
    match i % 10 {
        0 => format!("strictly exceeds {v}"),
        1 => format!("is strictly above {v}"),
        2 => format!("is greater than {v}"),
        3 => format!("exceeds {v}"),
        4 => format!("goes above {v}"),
        5 => format!("is over {v}"),
        6 => format!("> {v}"),
        7 => format!("is strictly greater than {v}"),
        8 => format!("surpasses {v}"),
        _ => format!("is above {v}"),
    }
}

pub(super) fn ge_p(i: usize, v: i64) -> String {
    match i % 10 {
        0 => format!("is at least {v}"),
        1 => format!("is {v} or higher"),
        2 => format!("is {v} or above"),
        3 => format!("reaches at least {v}"),
        4 => format!("reaches {v} or more"),
        5 => format!("is at or above {v}"),
        6 => format!(">= {v}"),
        7 => format!("is no less than {v}"),
        8 => format!("meets a minimum of {v}"),
        _ => format!("stays at or above {v}"),
    }
}

pub(super) fn eq_p(i: usize, v: i64) -> String {
    match i % 4 {
        0 => format!("equals {v}"),
        1 => format!("is equal to {v}"),
        2 => format!("== {v}"),
        _ => format!("is exactly {v}"),
    }
}

pub(super) fn ne_p(i: usize, v: i64) -> String {
    match i % 4 {
        0 => format!("differs from {v}"),
        1 => format!("is not {v}"),
        2 => format!("!= {v}"),
        _ => format!("is not equal to {v}"),
    }
}

pub(super) fn bool_p(var: VarName, val: bool, style: usize) -> String {
    let n = var.as_str();
    match (val, style % 8) {
        (true, 0) => format!("{n} is true"),
        (true, 1) => format!("{n} is enabled"),
        (true, 2) => format!("{n} is active"),
        (true, 3) => format!("{n} holds"),
        (true, 4) => format!("{n} is on"),
        (true, 5) => format!("{n} == 1"),
        (true, 6) => format!("{n} is set to true"),
        (true, _) => format!("{n} is present"),
        (false, 0) => format!("{n} is false"),
        (false, 1) => format!("{n} is disabled"),
        (false, 2) => format!("{n} is off"),
        (false, 3) => format!("{n} is inactive"),
        (false, 4) => format!("{n} is not active"),
        (false, 5) => format!("{n} == 0"),
        (false, 6) => format!("{n} is absent"),
        (false, _) => format!("{n} does not hold"),
    }
}

pub(super) fn allow_v(i: usize) -> &'static str {
    const V: &[&str] = &[
        "Allow the request",
        "Permit the operation",
        "Grant execution",
        "Authorize the workload",
        "Approve the call",
        "Accept the transaction",
        "Admit the job",
        "Clear the action",
        "Pass the traffic",
        "Enable processing",
    ];
    V[i % V.len()]
}

pub(super) fn allow_passive(i: usize) -> &'static str {
    const V: &[&str] = &[
        "Requests are permitted",
        "Execution is authorized",
        "Traffic is admitted",
        "The call is approved",
        "Operations are allowed",
        "Workloads are cleared",
    ];
    V[i % V.len()]
}

pub(super) fn deny_v(i: usize) -> &'static str {
    const V: &[&str] = &[
        "Reject any request",
        "Block every action",
        "Deny any traffic",
        "Refuse execution",
        "Drop the workload",
        "Forbid the transaction",
    ];
    V[i % V.len()]
}

pub(super) fn cond_open(i: usize) -> &'static str {
    const O: &[&str] = &[
        "For requests where",
        "Whenever",
        "Given that",
        "Under the precondition that",
        "When",
        "Provided",
        "Assuming",
        "In cases where",
        "If",
        "Subject to the condition that",
    ];
    O[i % O.len()]
}

pub(super) fn req_v(i: usize) -> &'static str {
    const R: &[&str] = &[
        "require",
        "enforce",
        "demand that",
        "mandate that",
        "ensure",
        "the caller must satisfy",
    ];
    R[i % R.len()]
}
