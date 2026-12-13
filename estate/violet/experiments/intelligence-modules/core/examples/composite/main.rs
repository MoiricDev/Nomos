//! Example shell: route first, then replay the frozen observations. No weights are loaded.
mod policy;

use policy::{AdvisoryPort, Goal, MazeGoal, MazeGrade, MazeProducer, Plan, RustForm, RustGrade};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, env, error::Error, io};
use violet_modules::coordination::{
    CandidateVerdict, CaseVerdicts, Coordinator, Effect, Observation,
};
use violet_modules::{CONTRACTS, Catalog, Reply, Request};

const MAZES: &str = include_str!("../../../../capability-atlas/composition/result.json");
const PROGRAMS: &str = include_str!("../../../../capability-atlas/rust-generation/result.json");
const ADD_CASE: &str = include_str!("../../../../composite/operator-critic/example/cases.jsonl");
const ADD_RESULT: &str = include_str!("../../../../composite/operator-critic/example/result.json");

type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Deserialize)]
struct MazeSelections {
    breadth_first_search: MazeGrade,
    hrm_update_4: MazeGrade,
}

#[derive(Deserialize)]
struct MazeCase {
    selection_grades: MazeSelections,
}

#[derive(Deserialize)]
struct Mazes {
    per_case: Vec<MazeCase>,
}

fn maze_count(rows: &[MazeCase], objective: MazeGoal) -> Result<usize> {
    let Plan::Maze {
        producer: source,
        check,
    } = (Goal::Maze {
        objective,
        reference_available: true,
    })
    .plan()
    else {
        return Err("maze replay has no route".into());
    };
    Ok(rows
        .iter()
        .filter(|row| {
            let grade = match source {
                MazeProducer::BreadthFirstSearch => &row.selection_grades.breadth_first_search,
                MazeProducer::HrmUpdateFour => &row.selection_grades.hrm_update_4,
            };
            check.passes(grade)
        })
        .count())
}

#[derive(Deserialize)]
struct Programs {
    cases: Vec<RustGrade>,
}

#[derive(Deserialize)]
struct RustPanel {
    supplemental_qwen_complete_definitions: Programs,
    models: BTreeMap<String, Programs>,
}

fn rust_count(label: &str, runs: &Programs) {
    let passed = runs.cases.iter().filter(|g| g.passed_tests()).count();
    println!(
        "{label}: {passed}/{} compiled and passed the published tests",
        runs.cases.len()
    );
}

#[derive(Deserialize)]
struct AuditRecord {
    inference_choices: BTreeMap<String, Value>,
    verdicts: Vec<CandidateVerdict>,
    decision: Value,
}

fn replay_operator(catalog: &Catalog) -> Result<Value> {
    let request: Request = serde_json::from_str(ADD_CASE)?;
    let record: AuditRecord = serde_json::from_str(ADD_RESULT)?;
    let Plan::AuditOperators {
        proposer,
        reviewer,
        verification,
    } = (Goal::AuditRustOperator {
        tests_available: true,
    })
    .plan()
    else {
        return Err("operator route did not request a checked audit".into());
    };
    let mut audit =
        Coordinator::with_policy(catalog, proposer, reviewer, vec![request], verification)?;
    for effect in audit.pending() {
        let Effect::Infer {
            role,
            module,
            cases,
        } = effect
        else {
            return Err("expected inference".into());
        };
        let op = record
            .inference_choices
            .get(&module)
            .ok_or("missing archived inference")?;
        let replies = cases
            .into_iter()
            .map(|case| Reply {
                id: case.id,
                prediction: json!({"kind": "rust_operator_prediction", "operator": op}),
            })
            .collect();
        audit.observe(Observation::Inference {
            role,
            module,
            replies,
        })?;
    }
    let [Effect::Test { .. }] = audit.pending().as_slice() else {
        return Err("agreement bypassed the independent check".into());
    };
    let graded_id = record.decision["id"]
        .as_str()
        .ok_or("missing archived case ID")?;
    audit.observe(Observation::Evidence {
        evaluator: "public-add-examples".into(),
        cases: vec![CaseVerdicts {
            id: graded_id.into(),
            verdicts: record.verdicts,
        }],
    })?;
    let [resolution] = audit.results().ok_or("missing decision")? else {
        return Err("expected one operator decision".into());
    };
    let actual = serde_json::to_value(resolution)?;
    if actual != record.decision {
        return Err("decision differs from archived example".into());
    }
    Ok(actual)
}

fn replay(catalog: &Catalog) -> Result<()> {
    let mazes: Mazes = serde_json::from_str(MAZES)?;
    let rows = &mazes.per_case;
    for (goal, title) in [
        (MazeGoal::AnyShortestPath, "Any shortest path / BFS"),
        (MazeGoal::PublishedGrid, "Published grid / HRM update 4"),
    ] {
        println!(
            "{title}: {}/{} met the requested objective",
            maze_count(rows, goal)?,
            rows.len()
        );
    }
    let src: RustPanel = serde_json::from_str(PROGRAMS)?;
    let Plan::CompileAndTestWholeFunction { proposer: module } = (Goal::GenerateRust {
        form: RustForm::WholeFunction,
        tests_available: true,
    })
    .plan() else {
        return Err("whole-function replay has no route".into());
    };
    rust_count(
        &format!("Whole function / {module} (supplemental)"),
        &src.supplemental_qwen_complete_definitions,
    );
    if matches!(
        (Goal::GenerateRust {
            form: RustForm::Body,
            tests_available: true
        })
        .plan(),
        Plan::Open { .. }
    ) {
        println!("Body continuation: abstain by default. Registered outcomes:");
        for (module, results) in &src.models {
            rust_count(module, results);
        }
    }
    println!(
        "Two-model Rust operator audit: {}",
        replay_operator(catalog)?
    );
    Ok(())
}

#[derive(Deserialize)]
struct Exchange {
    request: Request,
    producer: String,
    reply: Reply,
}

fn main() -> Result<()> {
    let args = env::args().skip(1).collect::<Vec<_>>();
    if args.as_slice() == ["plan"] {
        let goal: Goal = serde_json::from_reader(io::stdin().lock())?;
        println!("{}", serde_json::to_string(&goal.plan())?);
        return Ok(());
    }
    let catalog = Catalog::from_json(CONTRACTS)?;
    let port = match args.as_slice() {
        [] => return replay(&catalog),
        [arg] if arg == "rank-pair" => AdvisoryPort::OrderSudokuPair,
        [arg] if arg == "forecast" => AdvisoryPort::ForecastPushT,
        _ => return Err("usage: composite [plan | rank-pair | forecast]".into()),
    };
    let exchange: Exchange = serde_json::from_reader(io::stdin().lock())?;
    let id = exchange.request.id.clone();
    let advice = port.observe(
        &catalog,
        exchange.request,
        &exchange.producer,
        exchange.reply,
    )?;
    println!("{}", json!({"id": id, "result": advice}));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changing_the_maze_goal_changes_whether_an_alternate_shortest_path_passes() {
        let alternate = MazeGrade {
            structural: true,
            shortest: true,
            exact: false,
        };
        assert!(MazeGoal::AnyShortestPath.passes(&alternate));
        assert!(!MazeGoal::PublishedGrid.passes(&alternate));
        let rows: Mazes = serde_json::from_str(MAZES).unwrap();
        assert_eq!(rows.per_case.len(), 12);
        assert_eq!(
            maze_count(&rows.per_case, MazeGoal::AnyShortestPath).unwrap(),
            12
        );
        assert_eq!(
            maze_count(&rows.per_case, MazeGoal::PublishedGrid).unwrap(),
            9
        );
    }

    #[test]
    fn rust_needs_both_compile_and_behavioral_evidence() {
        for (compiled, status, pass) in [
            (true, "pass", true),
            (false, "pass", false),
            (true, "assertion_failed", false),
        ] {
            let grade: RustGrade =
                serde_json::from_value(json!({ "compiled": compiled, "status": status })).unwrap();
            assert_eq!(grade.passed_tests(), pass);
        }
        assert!(RustForm::Body.research_delegate().is_none());
        let catalog = Catalog::from_json(CONTRACTS).unwrap();
        assert_eq!(
            replay_operator(&catalog).unwrap()["origin"]["kind"],
            "supplied_test"
        );
    }

    #[test]
    fn a_missing_oracle_leaves_the_task_open_before_inference() {
        assert!(matches!(
            Goal::Maze {
                objective: MazeGoal::PublishedGrid,
                reference_available: false
            }
            .plan(),
            Plan::Open { .. }
        ));
        assert!(matches!(
            Goal::GenerateRust {
                form: RustForm::WholeFunction,
                tests_available: false
            }
            .plan(),
            Plan::Open { .. }
        ));
        assert!(matches!(
            Goal::Maze {
                objective: MazeGoal::AnyShortestPath,
                reference_available: false
            }
            .plan(),
            Plan::Maze {
                producer: MazeProducer::BreadthFirstSearch,
                ..
            }
        ));
    }

    #[test]
    fn ranking_returns_a_candidate_index_and_rejects_an_out_of_range_choice() {
        let catalog = Catalog::from_json(CONTRACTS).unwrap();
        let port = AdvisoryPort::OrderSudokuPair;
        let option = json!({"kind":"sudoku_solution","cells":"1".repeat(81)});
        let request = Request {
            id: "s1".into(),
            case: json!({"kind":"energy_pair",
          "puzzle":{"kind":"sudoku_board","cells":"0".repeat(81)}, "options":[option,option]}),
        };
        let reply = |choice| Reply {
            id: "s1".into(),
            prediction: json!({"kind":"energy_pair","choice":choice}),
        };
        assert!(matches!(
            port.observe(&catalog, request.clone(), port.module(), reply(1))
                .unwrap(),
            policy::Advice::PreferredCandidate { index: 1 }
        ));
        assert!(
            port.observe(&catalog, request, port.module(), reply(2))
                .is_err()
        );
    }

    #[test]
    fn a_forecast_is_bound_to_its_source_case_and_embedding_port() {
        let catalog = Catalog::from_json(CONTRACTS).unwrap();
        let port = AdvisoryPort::ForecastPushT;
        let request = Request {
            id: "p1".into(),
            case: json!({"kind":"pusht_next_embedding",
            "history":["a","b","c"], "actions":vec![vec![0;10];3]}),
        };
        let reply = |id: &str, width| Reply {
            id: id.into(),
            prediction: json!({"kind":"latent_embedding","embedding": vec![0;width]}),
        };
        assert!(
            port.observe(&catalog, request.clone(), port.module(), reply("p1", 192))
                .is_ok()
        );
        assert!(
            port.observe(&catalog, request.clone(), port.module(), reply("p2", 192))
                .is_err()
        );
        assert!(
            port.observe(&catalog, request.clone(), port.module(), reply("p1", 191))
                .is_err()
        );
        assert!(
            port.observe(&catalog, request, "cram-sudoku-pair", reply("p1", 192))
                .is_err()
        );
    }
}
