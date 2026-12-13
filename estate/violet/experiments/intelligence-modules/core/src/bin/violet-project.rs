//! Derive a specialist input from the same evidence prefix used by the Rust world reducer.
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::{self, BufRead, Read};
use violet_modules::Outcome;
use violet_modules::world::{
    Decision, Event, EventData, MAX_VIEW_BYTES, Query, Span, Support, World,
};

const PROJECTION_VERSION: u32 = 1;
const MAX_LINE_BYTES: usize = 1024 * 1024;

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Task {
    Visual {
        scene: Query,
    },
    GraphRank {
        graph: Query,
        candidates: Query,
    },
    Causal {
        variables: Query,
        mechanisms: Query,
        observations: Query,
    },
    Text {
        context: Query,
    },
    Code {
        source: Query,
        requirements: Query,
    },
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    events: Vec<Event>,
    as_known_ms: u64,
    max_bytes: usize,
    task: Task,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "shape", rename_all = "snake_case", deny_unknown_fields)]
enum Shape {
    Rect {
        x: u16,
        y: u16,
        width: u16,
        height: u16,
    },
    Circle {
        x: u16,
        y: u16,
        radius: u16,
    },
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Scene {
    width: u16,
    height: u16,
    shapes: Vec<Shape>,
}

fn render(scene: Scene) -> Outcome<String> {
    let Scene {
        width,
        height,
        shapes,
    } = scene;
    if width == 0 || height == 0 || width > 2048 || height > 2048 || shapes.len() > 128 {
        return Err("scene exceeds the renderer bounds".into());
    }
    let mut svg =
        format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}">"#);
    for shape in shapes {
        let markup = match shape {
            Shape::Rect {
                x,
                y,
                width: w,
                height: h,
            } if w > 0
                && h > 0
                && x.checked_add(w).is_some_and(|end| end <= width)
                && y.checked_add(h).is_some_and(|end| end <= height) =>
            {
                format!(r#"<rect x="{x}" y="{y}" width="{w}" height="{h}"/>"#)
            }
            Shape::Circle { x, y, radius }
                if radius > 0
                    && x >= radius
                    && y >= radius
                    && x.checked_add(radius).is_some_and(|end| end <= width)
                    && y.checked_add(radius).is_some_and(|end| end <= height) =>
            {
                format!(r#"<circle cx="{x}" cy="{y}" r="{radius}"/>"#)
            }
            _ => {
                return Err("scene contains geometry outside its declared coordinate space".into());
            }
        };
        svg.push_str(&markup);
    }
    svg.push_str("</svg>");
    Ok(svg)
}

fn support_spans<'a>(
    supports: &[Support],
    spans: &'a BTreeMap<String, Span>,
) -> Outcome<BTreeMap<String, &'a Span>> {
    supports
        .iter()
        .flat_map(|support| &support.observations)
        .map(|id| {
            spans
                .get(id)
                .map(|span| (id.clone(), span))
                .ok_or_else(|| "support refers to an absent observation".into())
        })
        .collect()
}

fn project(request: Request) -> Outcome<Value> {
    let Request {
        events,
        as_known_ms,
        max_bytes,
        task,
    } = request;
    if max_bytes < 128 || max_bytes > MAX_VIEW_BYTES {
        return Err("projection budget must be within 128..32768 bytes".into());
    }
    let mut world = World::default();
    let mut spans = BTreeMap::new();
    if !events
        .windows(2)
        .all(|pair| pair[0].observed_ms <= pair[1].observed_ms)
    {
        return Err("projection input must be ordered by observation time".into());
    }
    for event in events
        .into_iter()
        .take_while(|event| event.observed_ms <= as_known_ms)
    {
        if let EventData::Observe { span, .. } = &event.data {
            spans.insert(event.id.clone(), span.clone());
        }
        world.apply(event)?;
    }
    let (kind, fields) = match task {
        Task::Visual { scene } => ("visual", vec![("scene", scene)]),
        Task::GraphRank { graph, candidates } => (
            "graph_rank",
            vec![("graph", graph), ("candidates", candidates)],
        ),
        Task::Causal {
            variables,
            mechanisms,
            observations,
        } => (
            "causal",
            vec![
                ("variables", variables),
                ("mechanisms", mechanisms),
                ("observations", observations),
            ],
        ),
        Task::Text { context } => ("text", vec![("context", context)]),
        Task::Code {
            source,
            requirements,
        } => (
            "code",
            vec![("source", source), ("requirements", requirements)],
        ),
    };
    let mut payload = BTreeMap::new();
    let mut unavailable = BTreeMap::new();
    for (field, binding) in fields {
        let view = world.view(&binding)?;
        if view.status != Decision::Known {
            unavailable.insert(field, view.status);
            continue;
        }
        let source_spans = support_spans(&view.support, &spans)?;
        let material = view.value.ok_or("known binding has no value")?;
        let value = match kind {
            "visual" => {
                let scene: Scene =
                    serde_json::from_str(&material).map_err(|error| error.to_string())?;
                json!({"format":"image/svg+xml","renderer":"1","coordinate_space":"svg_viewbox","svg":render(scene)?})
            }
            "graph_rank" | "causal" => {
                let value: Value =
                    serde_json::from_str(&material).map_err(|error| error.to_string())?;
                if !value.is_array() && !value.is_object() {
                    return Err(format!("structured input {field} needs an object or array"));
                }
                value
            }
            _ => Value::String(material),
        };
        payload.insert(
            field,
            json!({
                "binding":binding, "value":value, "support":view.support, "spans":source_spans
            }),
        );
    }
    let result = json!({
        "version":PROJECTION_VERSION, "kind":kind,
        "as_known_ms":as_known_ms, "timebase":"milliseconds",
        "status":if unavailable.is_empty() { "ready" } else { "incomplete" },
        "payload":payload, "unavailable":unavailable,
    });
    if serde_json::to_vec(&result)
        .map_err(|error| error.to_string())?
        .len()
        > max_bytes
    {
        return Ok(json!({"version":PROJECTION_VERSION,"kind":kind,"status":"out_of_budget"}));
    }
    Ok(result)
}

fn main() -> io::Result<()> {
    let mut reader = io::stdin().lock();
    let mut raw = Vec::new();
    loop {
        raw.clear();
        if (&mut reader)
            .take((MAX_LINE_BYTES + 1) as u64)
            .read_until(b'\n', &mut raw)?
            == 0
        {
            return Ok(());
        }
        if raw.len() > MAX_LINE_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "projection row exceeds 1 MiB",
            ));
        }
        let result = serde_json::from_slice(&raw)
            .map_err(|error| error.to_string())
            .and_then(project)
            .unwrap_or_else(|error| json!({"error":error}));
        println!("{result}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visible_prefix_distinguishes_verified_geometry_from_a_later_review() {
        let request = json!({
            "events":[
                {"id":"o","observed_ms":10,"data":{"kind":"observe","span":{
                    "source":"scene","start_ms":0,"end_ms":10,"object_sha256":"a".repeat(64)},
                    "modality":"video","text":null}},
                {"id":"p","observed_ms":10,"data":{"kind":"propose","claim":{
                    "entity":"scene","predicate":"geometry","value":json!({
                        "width":10,"height":10,"shapes":[{"shape":"rect","x":2,"y":3,"width":4,"height":5}]
                    }).to_string(),"scope":"observed","effective_ms":10},"evidence":["o"]}},
                {"id":"r","observed_ms":20,"data":{"kind":"review","proposal":"p","verifier":"v",
                    "accepted":true,"evidence":["o"],"supersedes":null}}
            ],
            "as_known_ms":10,"max_bytes":4096,"task":{"kind":"visual","scene":{
                "entity":"scene","predicate":"geometry","scope":"observed","at_ms":10,"max_bytes":1024}}
        });
        let early = project(serde_json::from_value(request.clone()).unwrap()).unwrap();
        assert_eq!(early["status"], "incomplete");
        assert_eq!(early["unavailable"]["scene"], "unknown");
        assert!(early["payload"].as_object().unwrap().is_empty());
        let mut later = request;
        later["as_known_ms"] = json!(20);
        let visible = project(serde_json::from_value(later).unwrap()).unwrap();
        assert_eq!(visible["status"], "ready");
        assert_eq!(visible["payload"]["scene"]["spans"]["o"]["source"], "scene");
        assert!(
            visible["payload"]["scene"]["value"]["svg"]
                .as_str()
                .unwrap()
                .contains("<rect ")
        );
    }

    #[test]
    fn renderer_rejects_an_out_of_bounds_shape() {
        let scene = Scene {
            width: 10,
            height: 10,
            shapes: vec![Shape::Circle {
                x: 5,
                y: 5,
                radius: 6,
            }],
        };
        assert!(render(scene).is_err());
    }

    #[test]
    fn causal_projection_calls_out_missing_inputs_and_checks_total_budget() {
        let key = |predicate| json!({"entity":"cause","predicate":predicate,"scope":"observed","at_ms":1,"max_bytes":1024});
        let base = json!({
            "events":[], "as_known_ms":1, "max_bytes":4096,
            "task":{"kind":"causal","variables":key("vars"),
                    "mechanisms":key("equations"),"observations":key("readings")}
        });
        let snapshot = project(serde_json::from_value(base.clone()).unwrap()).unwrap();
        assert_eq!(snapshot["unavailable"]["mechanisms"], "unknown");
        assert_eq!(snapshot["unavailable"].as_object().unwrap().len(), 3);
        let mut constrained = base;
        constrained["max_bytes"] = json!(128);
        let response = project(serde_json::from_value(constrained).unwrap()).unwrap();
        assert_eq!(response["status"], "out_of_budget");
        assert!(serde_json::to_vec(&response).unwrap().len() <= 128);
    }
}
