//! Pure routing policy. A caller supplies the goal before any reference or grade is visible.
use serde::{Deserialize, Serialize};
use violet_modules::coordination::VerificationPolicy;
use violet_modules::{Catalog, Outcome, Reply, Request};

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MazeGoal {
    AnyShortestPath,
    PublishedGrid,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MazeProducer {
    BreadthFirstSearch,
    HrmUpdateFour,
}

#[derive(Deserialize)]
pub struct MazeGrade {
    pub structural: bool,
    pub shortest: bool,
    pub exact: bool,
}

impl MazeGoal {
    pub fn producer(self) -> MazeProducer {
        match self {
            Self::AnyShortestPath => MazeProducer::BreadthFirstSearch,
            Self::PublishedGrid => MazeProducer::HrmUpdateFour,
        }
    }

    pub fn passes(self, grade: &MazeGrade) -> bool {
        grade.structural
            && match self {
                Self::AnyShortestPath => grade.shortest,
                Self::PublishedGrid => grade.exact,
            }
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RustForm {
    WholeFunction,
    Body,
}

impl RustForm {
    /// The registered body interface has no default delegate on this evidence.
    pub fn research_delegate(self) -> Option<&'static str> {
        match self {
            Self::WholeFunction => Some("qwen-coder-instruct"),
            Self::Body => None,
        }
    }
}

#[derive(Deserialize)]
pub struct RustGrade {
    compiled: bool,
    status: String,
}

impl RustGrade {
    pub fn passed_tests(&self) -> bool {
        self.compiled && self.status == "pass"
    }
}

pub const PROPOSER: &str = "qwen-coder-instruct";
pub const REVIEWER: &str = "opendcoder-rust-operator";

#[derive(Clone, Copy)]
pub enum AdvisoryPort {
    OrderSudokuPair,
    ForecastPushT,
}

#[derive(Debug, serde::Serialize)]
#[serde(tag = "observation", rename_all = "snake_case")]
pub enum Advice {
    PreferredCandidate { index: usize },
    PredictedEmbedding { embedding: Vec<f64> },
}

impl AdvisoryPort {
    pub fn module(self) -> &'static str {
        match self {
            Self::OrderSudokuPair => "cram-sudoku-pair",
            Self::ForecastPushT => "lewm-pusht",
        }
    }

    /// The shell dispatches by module; the catalog checks the case ID and both native ports.
    pub fn observe(
        self,
        catalog: &Catalog,
        request: Request,
        producer: &str,
        reply: Reply,
    ) -> Outcome<Advice> {
        if producer != self.module() {
            return Err(format!("expected {}, received {producer}", self.module()));
        }
        let value = catalog
            .begin(self.module(), request)?
            .accept(reply)?
            .prediction;
        let decode_error = |e: serde_json::Error| e.to_string();
        match self {
            Self::OrderSudokuPair => {
                #[derive(Deserialize)]
                struct Order {
                    choice: usize,
                }
                let order: Order = serde_json::from_value(value).map_err(decode_error)?;
                Ok(Advice::PreferredCandidate {
                    index: order.choice,
                })
            }
            Self::ForecastPushT => {
                #[derive(Deserialize)]
                struct Forecast {
                    embedding: Vec<f64>,
                }
                let forecast: Forecast = serde_json::from_value(value).map_err(decode_error)?;
                Ok(Advice::PredictedEmbedding {
                    embedding: forecast.embedding,
                })
            }
        }
    }
}

/// A request declares what success means and which independent checks the host can supply.
#[derive(Deserialize)]
#[serde(tag = "goal", rename_all = "snake_case", deny_unknown_fields)]
pub enum Goal {
    Maze {
        objective: MazeGoal,
        #[serde(default)]
        reference_available: bool,
    },
    GenerateRust {
        form: RustForm,
        tests_available: bool,
    },
    AuditRustOperator {
        tests_available: bool,
    },
    RankSudokuPair,
    ForecastPushT,
}

#[derive(Serialize)]
#[serde(tag = "route", rename_all = "snake_case")]
pub enum Plan {
    Maze {
        producer: MazeProducer,
        check: MazeGoal,
    },
    CompileAndTestWholeFunction {
        proposer: &'static str,
    },
    AuditOperators {
        proposer: &'static str,
        reviewer: &'static str,
        verification: VerificationPolicy,
    },
    ObservePairOrder {
        module: &'static str,
    },
    ObserveForecast {
        module: &'static str,
    },
    Open {
        reason: &'static str,
    },
}

impl Goal {
    pub fn plan(self) -> Plan {
        match self {
            Self::Maze {
                objective: MazeGoal::PublishedGrid,
                reference_available: false,
            } => Plan::Open {
                reason: "published grid required for exact verification",
            },
            Self::Maze { objective, .. } => Plan::Maze {
                producer: objective.producer(),
                check: objective,
            },
            Self::GenerateRust {
                tests_available: false,
                ..
            }
            | Self::AuditRustOperator {
                tests_available: false,
            } => Plan::Open {
                reason: "behavioral tests required",
            },
            Self::GenerateRust { form, .. } => match form.research_delegate() {
                Some(proposer) => Plan::CompileAndTestWholeFunction { proposer },
                None => Plan::Open {
                    reason: "no qualifying body-continuation delegate",
                },
            },
            Self::AuditRustOperator { .. } => Plan::AuditOperators {
                proposer: PROPOSER,
                reviewer: REVIEWER,
                verification: VerificationPolicy::EveryCase,
            },
            Self::RankSudokuPair => Plan::ObservePairOrder {
                module: AdvisoryPort::OrderSudokuPair.module(),
            },
            Self::ForecastPushT => Plan::ObserveForecast {
                module: AdvisoryPort::ForecastPushT.module(),
            },
        }
    }
}
