//! The interchange boundary reads no files, starts no jobs and owns no model weights.
pub mod coordination;
pub mod lifecycle;
pub mod review;
pub mod world;

use std::collections::{BTreeMap, HashSet};

use jsonschema::Validator;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub type Outcome<T> = Result<T, String>;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub id: String,
    pub case: Value,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Reply {
    pub id: String,
    pub prediction: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Signature {
    #[serde(default)]
    coalesce_shards: bool,
    input: String,
    output: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Definition {
    version: u32,
    ports: BTreeMap<String, Value>,
    modules: BTreeMap<String, Signature>,
    #[serde(default, rename = "$defs")]
    definitions: BTreeMap<String, Value>,
}

pub struct Catalog {
    ports: BTreeMap<String, Validator>,
    modules: BTreeMap<String, Signature>,
}

pub struct Invocation<'a> {
    pub request: Request,
    signature: &'a Signature,
    catalog: &'a Catalog,
}

impl Catalog {
    /// Port names identify a shared meaning within this version of the catalog.
    pub fn from_json(source: &str) -> Outcome<Self> {
        let definition: Definition = serde_json::from_str(source).map_err(|e| e.to_string())?;
        if definition.version != 1 {
            return Err("unsupported interchange version".into());
        }
        let mut ports = BTreeMap::new();
        for (name, mut schema) in definition.ports {
            let object = schema
                .as_object_mut()
                .ok_or_else(|| format!("expected a schema object for {name}"))?;
            if let Some(fields) = object.get_mut("properties").and_then(Value::as_object_mut) {
                if !fields.contains_key("kind") {
                    fields.insert("kind".into(), json!({"const": name}));
                    object
                        .entry("required")
                        .or_insert_with(|| json!([]))
                        .as_array_mut()
                        .ok_or_else(|| format!("expected a required field list for {name}"))?
                        .push(json!("kind"));
                }
            }
            if !definition.definitions.is_empty() {
                let local = object
                    .entry("$defs")
                    .or_insert_with(|| json!({}))
                    .as_object_mut()
                    .ok_or_else(|| format!("expected a definition object for {name}"))?;
                for (key, schema) in &definition.definitions {
                    local.entry(key.clone()).or_insert_with(|| schema.clone());
                }
            }
            let validator = jsonschema::validator_for(&schema).map_err(|e| e.to_string())?;
            ports.insert(name, validator);
        }
        for (module, signature) in &definition.modules {
            if !ports.contains_key(&signature.input) || !ports.contains_key(&signature.output) {
                return Err(format!("undeclared port on {module}"));
            }
        }
        Ok(Self {
            ports,
            modules: definition.modules,
        })
    }

    fn signature(&self, module: &str) -> Outcome<&Signature> {
        self.modules
            .get(module)
            .ok_or_else(|| format!("unknown module {module}"))
    }

    fn validate(&self, expected: &str, value: &Value) -> Outcome<()> {
        self.ports[expected]
            .validate(value)
            .map_err(|e| format!("{expected} {}: {e}", e.instance_path()))
    }

    /// Whether the adapter accepts independent shards in a single native invocation.
    pub fn coalesces_shards(&self, module: &str) -> Outcome<bool> {
        Ok(self.signature(module)?.coalesce_shards)
    }

    pub fn connect(&self, producer: &str, consumer: &str) -> Outcome<()> {
        let output = &self.signature(producer)?.output;
        let input = &self.signature(consumer)?.input;
        if output != input {
            return Err(format!(
                "{producer} returns {output}, {consumer} accepts {input}"
            ));
        }
        Ok(())
    }

    pub fn begin(&self, module: &str, request: Request) -> Outcome<Invocation<'_>> {
        if request.id.is_empty() || request.id.chars().count() > 128 {
            return Err("invalid case ID".into());
        }
        let signature = self.signature(module)?;
        self.validate(&signature.input, &request.case)?;
        Ok(Invocation {
            request,
            signature,
            catalog: self,
        })
    }

    pub fn batch(&self, module: &str, rows: Vec<Request>) -> Outcome<Vec<Invocation<'_>>> {
        self.signature(module)?;
        let mut ids = HashSet::new();
        rows.into_iter()
            .map(|row| {
                if !ids.insert(row.id.clone()) {
                    return Err(format!("duplicate case {}", row.id));
                }
                self.begin(module, row)
            })
            .collect()
    }
}

impl Invocation<'_> {
    pub fn accept(self, reply: Reply) -> Outcome<Reply> {
        if reply.id != self.request.id {
            return Err(format!("expected {}, got {}", self.request.id, reply.id));
        }
        self.catalog
            .validate(&self.signature.output, &reply.prediction)?;
        Ok(reply)
    }
}

/// Join by opaque ID so a batched or concurrent model can legitimately reorder its replies.
pub fn finish(calls: Vec<Invocation<'_>>, replies: Vec<Reply>) -> Outcome<Vec<Reply>> {
    if calls.len() != replies.len() {
        return Err("request and prediction counts differ".into());
    }
    let mut by_id = BTreeMap::new();
    for reply in replies {
        if by_id.insert(reply.id.clone(), reply).is_some() {
            return Err("duplicate reply ID".into());
        }
    }
    calls
        .into_iter()
        .map(|call| {
            let reply = by_id
                .remove(&call.request.id)
                .ok_or_else(|| format!("missing {}", call.request.id))?;
            call.accept(reply)
        })
        .collect()
}

pub const CONTRACTS: &str = include_str!("../contracts.json");

#[cfg(test)]
mod tests {
    use super::*;

    fn request(id: &str) -> Request {
        Request {
            id: id.into(),
            case: json!({"kind":"article","text":"Witness."}),
        }
    }
    fn reply(id: &str) -> Reply {
        Reply {
            id: id.into(),
            prediction: json!({"kind":"summary","text":"A witness."}),
        }
    }

    #[test]
    fn records_must_retain_meaning_and_identity() {
        let c = Catalog::from_json(CONTRACTS).unwrap();
        assert!(
            c.begin(
                "ncm-xsum",
                Request {
                    id: "1".into(),
                    case: json!({"kind":"article","text":7})
                }
            )
            .is_err()
        );
        assert!(
            c.begin(
                "ncm-xsum",
                Request {
                    id: "1".into(),
                    case: json!({"kind":"article","text":"Hi","reference":"secret"})
                }
            )
            .is_err()
        );
        assert!(
            c.begin("ncm-xsum", request("1"))
                .unwrap()
                .accept(reply("2"))
                .is_err()
        );
        assert!(c.connect("ncm-tinystories", "ncm-xsum").is_err());
        assert!(c.connect("ncm-sudoku-easy", "sudoku-grid-checker").is_ok());
        assert!(c.batch("unregistered-module", Vec::new()).is_err());
        assert!(
            c.batch("ncm-xsum", vec![request("a"), request("a")])
                .is_err()
        );
        assert!(
            finish(
                c.batch("ncm-xsum", vec![request("a"), request("b")])
                    .unwrap(),
                vec![reply("a"), reply("a")]
            )
            .is_err()
        );
        let out = finish(
            c.batch("ncm-xsum", vec![request("a"), request("b")])
                .unwrap(),
            vec![reply("b"), reply("a")],
        )
        .unwrap();
        assert_eq!(out[0].id, "a");
    }
}
