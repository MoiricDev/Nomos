use crate::words;
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

const ATTRS: [&str; 4] = ["size", "color", "material", "shape"];
const DIRECTIONS: [&str; 4] = ["left", "right", "front", "behind"];

pub(super) struct Scene {
    objects: Vec<[String; 4]>,
    relationships: BTreeMap<String, Vec<Vec<usize>>>,
}

fn scene(evidence: &Value) -> Option<Scene> {
    let objects: Vec<[String; 4]> = evidence
        .get("objects")?
        .as_array()?
        .iter()
        .map(|obj| {
            if obj.is_array() {
                return serde_json::from_value(obj.clone()).ok();
            }
            let values = ATTRS
                .iter()
                .map(|k| Some(obj.get(*k)?.as_str()?.to_owned()))
                .collect::<Option<Vec<_>>>()?;
            values.try_into().ok()
        })
        .collect::<Option<_>>()?;
    let relationships: BTreeMap<String, Vec<Vec<usize>>> =
        serde_json::from_value(evidence.get("relationships")?.clone()).ok()?;
    let n = objects.len();
    if objects.len() > 32
        || DIRECTIONS.iter().any(|&dir| {
            relationships
                .get(dir)
                .is_none_or(|rows| rows.len() != n || rows.iter().flatten().any(|&idx| idx >= n))
        })
    {
        return None;
    }
    Some(Scene {
        objects,
        relationships,
    })
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "operator", rename_all = "snake_case")]
enum Set {
    Filter { attributes: Vec<(usize, String)> },
    Intersection { a: Box<Set>, b: Box<Set> },
    Union { a: Box<Set>, b: Box<Set> },
    Related { direction: String, anchor: Box<Set> },
    Same { attribute: usize, anchor: Box<Set> },
}

#[derive(Debug, Serialize)]
#[serde(tag = "operator", rename_all = "snake_case")]
enum Program {
    Count { objects: Set },
    Exists { objects: Set },
    Attribute { attribute: usize, objects: Set },
    CompareCount { comparison: String, a: Set, b: Set },
    CompareAttribute { attribute: usize, a: Set, b: Set },
}

impl Set {
    fn execute(&self, scene: &Scene) -> Option<BTreeSet<usize>> {
        match self {
            Self::Filter { attributes } => Some(
                scene
                    .objects
                    .iter()
                    .enumerate()
                    .filter(|(_, obj)| attributes.iter().all(|(a, v)| obj[*a] == *v))
                    .map(|(i, _)| i)
                    .collect(),
            ),
            Self::Intersection { a, b } => Some(
                a.execute(scene)?
                    .intersection(&b.execute(scene)?)
                    .copied()
                    .collect(),
            ),
            Self::Union { a, b } => Some(
                a.execute(scene)?
                    .union(&b.execute(scene)?)
                    .copied()
                    .collect(),
            ),
            Self::Related { direction, anchor } => {
                let anchor = unique(&anchor.execute(scene)?)?;
                Some(
                    scene
                        .relationships
                        .get(direction)?
                        .get(anchor)?
                        .iter()
                        .copied()
                        .collect(),
                )
            }
            Self::Same { attribute, anchor } => {
                let anchor = unique(&anchor.execute(scene)?)?;
                let value = &scene.objects[anchor][*attribute];
                Some(
                    scene
                        .objects
                        .iter()
                        .enumerate()
                        .filter(|(i, obj)| *i != anchor && obj[*attribute] == *value)
                        .map(|(i, _)| i)
                        .collect(),
                )
            }
        }
    }
}

fn unique(values: &BTreeSet<usize>) -> Option<usize> {
    (values.len() == 1)
        .then(|| values.first().copied())
        .flatten()
}

impl Program {
    fn execute(&self, scene: &Scene) -> Option<String> {
        let yn = |x| if x { "yes" } else { "no" };
        match self {
            Self::Count { objects } => Some(objects.execute(scene)?.len().to_string()),
            Self::Exists { objects } => Some(yn(!objects.execute(scene)?.is_empty()).to_owned()),
            Self::Attribute { attribute, objects } => {
                Some(scene.objects[unique(&objects.execute(scene)?)?][*attribute].clone())
            }
            Self::CompareCount { comparison, a, b } => {
                let a = a.execute(scene)?.len();
                let b = b.execute(scene)?.len();
                Some(
                    yn(match comparison.as_str() {
                        "lt" => a < b,
                        "gt" => a > b,
                        "eq" => a == b,
                        _ => return None,
                    })
                    .to_owned(),
                )
            }
            Self::CompareAttribute { attribute, a, b } => {
                let a = unique(&a.execute(scene)?)?;
                let b = unique(&b.execute(scene)?)?;
                Some(yn(scene.objects[a][*attribute] == scene.objects[b][*attribute]).to_owned())
            }
        }
    }
}

fn attribute(token: &str) -> Option<(usize, &str)> {
    match token {
        "small" | "tiny" => Some((0, "small")),
        "large" | "big" => Some((0, "large")),
        "gray" | "red" | "blue" | "green" | "brown" | "purple" | "cyan" | "yellow" => {
            Some((1, token))
        }
        "metal" | "metallic" | "shiny" => Some((2, "metal")),
        "rubber" | "matte" => Some((2, "rubber")),
        "cube" | "cubes" | "block" | "blocks" => Some((3, "cube")),
        "cylinder" | "cylinders" => Some((3, "cylinder")),
        "sphere" | "spheres" | "ball" | "balls" => Some((3, "sphere")),
        _ => None,
    }
}

fn filter(tokens: &[&str]) -> Set {
    Set::Filter {
        attributes: tokens
            .iter()
            .filter_map(|word| attribute(word).map(|(k, v)| (k, v.to_owned())))
            .collect(),
    }
}

fn position(tokens: &[&str], needle: &[&str]) -> Option<usize> {
    tokens.windows(needle.len()).position(|w| w == needle)
}

fn dimension(tokens: &[&str]) -> Option<usize> {
    tokens
        .iter()
        .find_map(|token| ATTRS.iter().position(|a| a == token))
        .or_else(|| position(tokens, &["made", "of"]).map(|_| 2))
}

fn phrase(tokens: &[&str], depth: usize) -> Option<Set> {
    if depth >= 12 {
        return None;
    }
    if let Some(i) = position(tokens, &["either"])
        && let Some(offset) = position(&tokens[i + 1..], &["or"])
    {
        let j = i + 1 + offset;
        let union = Set::Union {
            a: Box::new(phrase(&tokens[i + 1..j], depth + 1)?),
            b: Box::new(phrase(&tokens[j + 1..], depth + 1)?),
        };
        return Some(Set::Intersection {
            a: Box::new(filter(&tokens[..i])),
            b: Box::new(union),
        });
    }
    if let Some(i) = position(tokens, &["or"]) {
        return Some(Set::Union {
            a: Box::new(phrase(&tokens[..i], depth + 1)?),
            b: Box::new(phrase(&tokens[i + 1..], depth + 1)?),
        });
    }
    let markers: &[(&[&str], &str)] = &[
        (&["in", "front", "of"], "front"),
        (&["left", "of"], "left"),
        (&["right", "of"], "right"),
        (&["behind"], "behind"),
        (&["same"], "same"),
    ];
    let first = markers
        .iter()
        .filter_map(|(needle, direction)| {
            position(tokens, needle).map(|pos| (pos, needle.len(), *direction))
        })
        .min_by_key(|&(pos, _, _)| pos);
    let Some((pos, size, direction)) = first else {
        return Some(filter(tokens));
    };
    let tail = &tokens[pos + size..];
    let restriction = if direction == "same" {
        let compared = position(tail, &["as"])?;
        Set::Same {
            attribute: dimension(&tail[..compared])?,
            anchor: Box::new(phrase(&tail[compared + 1..], depth + 1)?),
        }
    } else {
        Set::Related {
            direction: direction.to_owned(),
            anchor: Box::new(phrase(tail, depth + 1)?),
        }
    };
    Some(Set::Intersection {
        a: Box::new(filter(&tokens[..pos])),
        b: Box::new(restriction),
    })
}

fn compile(tokens: &[&str]) -> Option<Program> {
    if let Some(i) = position(tokens, &[";"]) {
        return Some(Program::Attribute {
            attribute: dimension(&tokens[i + 1..])?,
            objects: phrase(&tokens[..i], 0)?,
        });
    }
    for lead in [
        ["how", "many"].as_slice(),
        &["what", "number", "of"],
        &["what", "is", "the", "number", "of"],
        &["what", "amount", "of"],
    ] {
        if tokens.starts_with(lead) {
            return Some(Program::Count {
                objects: phrase(&tokens[lead.len()..], 0)?,
            });
        }
    }
    if tokens.starts_with(&["what"]) {
        let attribute = dimension(tokens)?;
        let parts = &tokens[1..];
        let end = if attribute == 2 && !parts.starts_with(&["material"]) {
            position(parts, &["made", "of"]).unwrap_or(parts.len())
        } else {
            parts.len()
        };
        return Some(Program::Attribute {
            attribute,
            objects: phrase(&parts[..end], 0)?,
        });
    }
    if let Some(i) = position(tokens, &["what"]) {
        return Some(Program::Attribute {
            attribute: dimension(&tokens[i + 1..])?,
            objects: phrase(&tokens[..i], 0)?,
        });
    }
    if let Some(i) = position(tokens, &["than"]) {
        let comparison = if tokens[..i]
            .iter()
            .any(|t| matches!(*t, "fewer" | "less" | "smaller"))
        {
            "lt"
        } else if tokens[..i].contains(&"more") || tokens[..i].contains(&"greater") {
            "gt"
        } else {
            return None;
        };
        return Some(Program::CompareCount {
            comparison: comparison.to_owned(),
            a: phrase(&tokens[..i], 0)?,
            b: phrase(&tokens[i + 1..], 0)?,
        });
    }
    if let Some(i) = position(tokens, &["and"]) {
        if position(&tokens[..i], &["number"]).is_some() {
            return Some(Program::CompareCount {
                comparison: "eq".to_owned(),
                a: phrase(&tokens[..i], 0)?,
                b: phrase(&tokens[i + 1..], 0)?,
            });
        }
        if let Some(n) = position(&tokens[i + 1..], &["same"]).map(|p| p + i + 1) {
            return Some(Program::CompareAttribute {
                attribute: dimension(&tokens[n + 1..])?,
                a: phrase(&tokens[..i], 0)?,
                b: phrase(&tokens[i + 1..n], 0)?,
            });
        }
    }
    let existence = [
        &["is", "there"][..],
        &["are", "there"],
        &["does", "there", "exist"],
        &["there", "is"],
    ]
    .iter()
    .any(|prefix| tokens.starts_with(prefix));
    if existence {
        return Some(Program::Exists {
            objects: phrase(tokens, 0)?,
        });
    }
    for verb in [&["have"][..], &["has"], &["made", "of"]] {
        if let Some(i) = position(tokens, verb)
            && let Some(s) =
                position(&tokens[i + verb.len()..], &["same"]).map(|p| p + i + verb.len())
            && let Some(j) = position(&tokens[s + 1..], &["as"]).map(|p| p + s + 1)
        {
            return Some(Program::CompareAttribute {
                attribute: dimension(&tokens[s + 1..j])?,
                a: phrase(&tokens[..i], 0)?,
                b: phrase(&tokens[j + 1..], 0)?,
            });
        }
    }
    None
}

fn direct(tokens: &[&str], scene: &Scene, general: bool) -> Option<String> {
    let endpoint = [
        &["that"][..],
        &["left", "of"],
        &["right", "of"],
        &["in", "front", "of"],
        &["behind"],
        &["same"],
        &["either"],
        &[";"],
    ]
    .iter()
    .filter_map(|marker| position(tokens, marker))
    .min()
    .unwrap_or(tokens.len());
    let Set::Filter { attributes } = filter(&tokens[..endpoint]) else {
        unreachable!()
    };
    let selected: Vec<_> = scene
        .objects
        .iter()
        .filter(|obj| attributes.iter().all(|(k, v)| obj[*k] == *v))
        .collect();
    if tokens.starts_with(&["how", "many"])
        || tokens.starts_with(&["what", "number"])
        || tokens.starts_with(&["what", "is", "the", "number"])
    {
        return Some(selected.len().to_string());
    }
    if tokens.contains(&"what") {
        let what = position(tokens, &["what"])?;
        let k = dimension(&tokens[what + 1..])?;
        return if general || selected.len() == 1 {
            Some(selected.first()?[k].clone())
        } else {
            None
        };
    }
    if ["is", "are", "does", "do", "there"].contains(tokens.first()?) {
        return Some(if !selected.is_empty() { "yes" } else { "no" }.to_owned());
    }
    None
}

pub fn solve(evidence: &Value, on: bool, general: bool, raw: bool) -> Option<(Value, Value)> {
    let question = if raw {
        evidence
    } else {
        evidence.get("question")?
    };
    let original = words(question)?.join(" ").to_ascii_lowercase();
    let source = original
        .replace('?', " ")
        .replace(';', " ; ")
        .replace(',', " ");
    let tokens: Vec<_> = source.split_ascii_whitespace().collect();
    if tokens.len() > 128 {
        return None;
    }
    let scene = if raw {
        crate::pixels::infer(std::path::Path::new("/input/image.png"))?
    } else {
        scene(evidence)?
    };
    if !on {
        return Some((Value::Null, json!(direct(&tokens, &scene, general)?)));
    }
    let program = compile(&tokens)?;
    Some((json!(program), json!(program.execute(&scene))))
}

pub(super) fn inferred_scene(data: &Value) -> Option<Scene> {
    scene(data)
}
