use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "route", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Decision {
    Direct {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        value: Option<String>,
    },
    Verify {
        verifier: Verifier,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        verdict: Option<Verdict>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        equivalent_to_spec: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        passed: Option<bool>,
    },
    Evidence,
    Clarify,
    Escalate,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Verifier {
    H46a,
    Rust,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Verdict {
    Sat,
    Unsat,
    Contradiction,
}

impl Decision {
    pub(super) fn requires_value(&self) -> bool {
        matches!(self, Self::Direct { value: Some(_) })
    }

    pub(super) fn validate(&self) -> Result<()> {
        ensure!(
            match self {
                Self::Verify {
                    verifier: Verifier::H46a,
                    verdict,
                    equivalent_to_spec,
                    passed,
                } => verdict.is_some() && equivalent_to_spec.is_some() && passed.is_none(),
                Self::Verify {
                    verifier: Verifier::Rust,
                    verdict,
                    equivalent_to_spec,
                    passed,
                } => verdict.is_none() && equivalent_to_spec.is_none() && passed.is_some(),
                Self::Direct { value: Some(value) } => !value.is_empty() && *value == value.trim(),
                _ => true,
            },
            "invalid typed decision {self:?}"
        );
        Ok(())
    }
}

pub(super) fn project(
    trace: &Value,
    requires_value: bool,
    reply: Option<&str>,
) -> Option<Decision> {
    let mut observed = trace["decision"].clone();
    match observed["route"].as_str()? {
        "verify" => {
            let mut outcome = observed["outcome"].as_object()?.clone();
            let verifier = outcome.remove("kind")?;
            outcome.insert("verifier".into(), verifier);
            outcome.insert("route".into(), "verify".into());
            observed = Value::Object(outcome);
        }
        "direct" => {
            if requires_value && observed["value"].is_null() {
                observed["value"] = reply.map(str::trim)?.into();
            } else if !requires_value {
                observed.as_object_mut()?.remove("value");
            }
        }
        _ => {}
    }
    let observed: Decision = serde_json::from_value(observed).ok()?;
    observed.validate().ok()?;
    Some(observed)
}
