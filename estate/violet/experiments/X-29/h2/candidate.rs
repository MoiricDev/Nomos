use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Read};

type Mask = u16;
type Result<T> = std::result::Result<T, &'static str>;
const MAX_NODES: usize = 8;
const MAX_REQUEST: usize = 32 * 1024;
const SOURCE_SIGN_THRESHOLD: f64 = 0.005;

fn bit(variable: usize) -> Mask {
    1 << variable
}

#[derive(Debug)]
struct Graph {
    names: Vec<String>,
    parents: Vec<Mask>,
    latent: Mask,
    order: Vec<usize>,
}

impl Graph {
    fn parse(background: &str) -> Result<Self> {
        let body = background
            .split_once("causal relationships: ")
            .ok_or("background")?
            .1;
        let mut names = BTreeSet::new();
        let mut edges = Vec::new();
        let mut hidden = Vec::new();
        for sentence in body.trim_end_matches('.').split(". ") {
            if let Some((parent, children)) = sentence.split_once(" has a direct effect on ") {
                names.insert(parent);
                for child in split_list(children) {
                    names.insert(child);
                    edges.push((parent, child));
                }
            } else if let Some(name) = sentence.strip_suffix(" is unobserved") {
                hidden.push(name);
            } else {
                return Err("background-clause");
            }
        }
        if names.is_empty() || names.len() > MAX_NODES || names.contains("") {
            return Err("graph-size");
        }
        let names: Vec<_> = names.into_iter().map(str::to_owned).collect();
        let mut graph = Self {
            parents: vec![0; names.len()],
            names,
            latent: 0,
            order: Vec::new(),
        };
        for (parent, child) in edges {
            let p = graph.variable(parent)?;
            let c = graph.variable(child)?;
            graph.parents[c] |= bit(p);
        }
        for name in hidden {
            graph.latent |= bit(graph.variable(name)?);
        }
        let mut done = 0;
        while graph.order.len() < graph.names.len() {
            let node = (0..graph.names.len())
                .find(|&node| done & bit(node) == 0 && graph.parents[node] & !done == 0)
                .ok_or("cyclic-graph")?;
            graph.order.push(node);
            done |= bit(node);
        }
        Ok(graph)
    }

    fn variable(&self, name: &str) -> Result<usize> {
        self.names
            .binary_search_by(|known| known.as_str().cmp(name))
            .map_err(|_| "unknown-variable")
    }

    fn descendants(&self, node: usize) -> Mask {
        let mut result = bit(node);
        for &candidate in &self.order {
            if self.parents[candidate] & result != 0 {
                result |= bit(candidate);
            }
        }
        result & !bit(node)
    }

    fn ancestors(parents: &[Mask], order: &[usize], mut mask: Mask) -> Mask {
        for &node in order.iter().rev() {
            if mask & bit(node) != 0 {
                mask |= parents[node];
            }
        }
        mask
    }

    fn separated(&self, parents: &[Mask], x: usize, y: usize, conditioned: Mask) -> bool {
        let ancestors = Self::ancestors(parents, &self.order, bit(x) | bit(y) | conditioned);
        let mut adjacent = [0; MAX_NODES];
        for node in 0..self.names.len() {
            if bit(node) & ancestors == 0 {
                continue;
            }
            for (parent, neighbors) in adjacent.iter_mut().enumerate().take(self.names.len()) {
                if parents[node] & bit(parent) != 0 {
                    *neighbors |= bit(node) | (parents[node] & !bit(parent));
                }
            }
            adjacent[node] |= parents[node];
        }
        let mut reached = bit(x);
        loop {
            let mut expanded = reached;
            for (node, neighbors) in adjacent.iter().enumerate().take(self.names.len()) {
                if reached & bit(node) != 0 {
                    expanded |= neighbors & !conditioned;
                }
            }
            if expanded == reached {
                return reached & bit(y) == 0;
            }
            reached = expanded;
        }
    }

    fn backdoor(&self, x: usize, y: usize, adjustment: Mask) -> bool {
        if adjustment & (bit(x) | bit(y) | self.descendants(x)) != 0 {
            return false;
        }
        let parents: Vec<_> = self.parents.iter().map(|mask| mask & !bit(x)).collect();
        self.separated(&parents, x, y, adjustment)
    }

    fn frontdoor(&self, x: usize, y: usize, mediator: usize) -> bool {
        if x == mediator
            || y == mediator
            || self.descendants(x) & bit(mediator) == 0
            || self.descendants(mediator) & bit(y) == 0
        {
            return false;
        }
        let mut parents = self.parents.clone();
        parents[mediator] = 0;
        Self::ancestors(&parents, &self.order, bit(y)) & bit(x) == 0
            && self.backdoor(x, mediator, 0)
            && self.backdoor(mediator, y, bit(x))
    }
}

fn split_list(value: &str) -> impl Iterator<Item = &str> {
    value
        .split(", ")
        .flat_map(|term| term.split(" and "))
        .map(|term| term.trim_start_matches("and "))
}

#[derive(Debug, Clone, Copy)]
struct Binding {
    mask: Mask,
    ones: Mask,
}

impl Binding {
    fn with(self, variable: usize, value: bool) -> Self {
        let flag = bit(variable);
        Self {
            mask: self.mask | flag,
            ones: (self.ones & !flag) | if value { flag } else { 0 },
        }
    }
}

const EMPTY: Binding = Binding { mask: 0, ones: 0 };

#[derive(Debug)]
struct Scm<'a> {
    graph: &'a Graph,
    probabilities: Vec<Vec<f64>>,
}

impl<'a> Scm<'a> {
    fn new(graph: &'a Graph, probabilities: Vec<Vec<f64>>) -> Result<Self> {
        if probabilities.len() != graph.names.len()
            || probabilities.iter().zip(&graph.parents).any(|(rows, p)| {
                rows.len() != (1 << p.count_ones()) || rows.iter().any(|v| !(0.0..=1.0).contains(v))
            })
        {
            return Err("incomplete-model");
        }
        Ok(Self {
            graph,
            probabilities,
        })
    }

    fn probability(&self, variable: usize, world: Mask) -> f64 {
        let mut index = 0;
        for parent in 0..self.graph.names.len() {
            if self.graph.parents[variable] & bit(parent) != 0 {
                index = (index << 1) | usize::from(world & bit(parent) != 0);
            }
        }
        self.probabilities[variable][index]
    }

    // For each node, accumulate the joint distribution of the factual,
    // mediator-reference, and action worlds under one uniform disturbance.
    fn worlds(
        &self,
        actions: [Binding; 3],
        factual: Binding,
        mediators: Mask,
        outcome: usize,
    ) -> Result<f64> {
        if [
            actions[0].mask,
            actions[1].mask,
            actions[2].mask,
            factual.mask,
            mediators,
        ]
        .into_iter()
        .any(|mask| mask >= 1 << self.graph.names.len())
            || outcome >= self.graph.names.len()
            || actions[2].mask & mediators != 0
        {
            return Err("invalid-binding");
        }
        let mut states = vec![([0; 3], 1.0)];
        for &node in &self.graph.order {
            let mut next = Vec::new();
            let flag = bit(node);
            for (world, mass) in states {
                let thresholds = [0, 1, 2].map(|target| self.probability(node, world[target]));
                let mut cuts = [0.0, thresholds[0], thresholds[1], thresholds[2], 1.0];
                cuts.sort_by(f64::total_cmp);
                for limits in cuts.windows(2).filter(|limits| limits[1] > limits[0]) {
                    let mut realized = world;
                    for target in 0..3 {
                        let value = if actions[target].mask & flag != 0 {
                            actions[target].ones & flag != 0
                        } else if target == 2 && mediators & flag != 0 {
                            realized[1] & flag != 0
                        } else {
                            limits[0] < thresholds[target]
                        };
                        if value {
                            realized[target] |= flag;
                        }
                    }
                    if factual.mask & flag == 0 || realized[0] & flag == factual.ones & flag {
                        next.push((realized, mass * (limits[1] - limits[0])));
                    }
                }
            }
            states = next;
        }
        let denominator = states.iter().map(|(_, mass)| mass).sum::<f64>();
        if denominator == 0.0 {
            return Err("impossible-factual");
        }
        Ok(states
            .iter()
            .filter(|(world, _)| world[2] & bit(outcome) != 0)
            .map(|(_, mass)| mass)
            .sum::<f64>()
            / denominator)
    }
}

#[derive(Debug)]
struct Table<'a> {
    outcome: &'a str,
    axes: Vec<[&'a str; 2]>,
    values: Vec<f64>,
}

fn starts_clause(text: &str) -> Result<(&str, &str, &str)> {
    if let Some(text) = text.strip_prefix("for ") {
        let (condition, rest) = text
            .split_once(", the probability of ")
            .ok_or("probability-clause")?;
        let (outcome, value) = rest.rsplit_once(" is ").ok_or("probability-value")?;
        return Ok((condition, outcome, value));
    }
    let text = text
        .strip_prefix("the overall probability of ")
        .or_else(|| text.strip_prefix("the probability of "))
        .ok_or("probability-clause")?;
    let (outcome, value) = text.rsplit_once(" is ").ok_or("probability-value")?;
    Ok(("", outcome, value))
}

fn read_tables(info: &str) -> Result<Vec<Table<'_>>> {
    let mut groups: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for clause in info.trim_end_matches('.').split("%. ") {
        let (condition, outcome, value) = starts_clause(clause)?;
        let value = value
            .trim_end_matches('%')
            .parse::<u8>()
            .map_err(|_| "probability-value")?;
        if value > 100 {
            return Err("probability-value");
        }
        groups
            .entry(outcome)
            .or_default()
            .push((condition, f64::from(value) / 100.0));
    }
    groups
        .into_iter()
        .map(|(outcome, rows)| {
            let axes = match rows.as_slice() {
                [("", _)] => Vec::new(),
                [(zero, _), (one, _)] if zero != one && !zero.is_empty() && !one.is_empty() => {
                    vec![[*zero, *one]]
                }
                [(c00, _), (c01, _), (c10, _), (c11, _)] => {
                    let splits: Vec<_> = c00
                        .match_indices(" and ")
                        .filter_map(|(index, _)| {
                            let (a0, b0) = (&c00[..index], &c00[index + 5..]);
                            let b1 = c01.strip_prefix(a0)?.strip_prefix(" and ")?;
                            let a1 = c10.strip_suffix(b0)?.strip_suffix(" and ")?;
                            (a0 != a1 && b0 != b1 && *c11 == format!("{a1} and {b1}"))
                                .then_some([[a0, a1], [b0, b1]])
                        })
                        .collect();
                    match splits.as_slice() {
                        [axes] => axes.to_vec(),
                        _ => return Err("ambiguous-table"),
                    }
                }
                _ => return Err("unsupported-table"),
            };
            Ok(Table {
                outcome,
                axes,
                values: rows.into_iter().map(|(_, value)| value).collect(),
            })
        })
        .collect()
}

fn word_set(text: &str) -> BTreeSet<&str> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| {
            !matches!(
                *word,
                "" | "a"
                    | "an"
                    | "the"
                    | "of"
                    | "to"
                    | "who"
                    | "is"
                    | "are"
                    | "people"
                    | "person"
                    | "individual"
                    | "individuals"
                    | "those"
                    | "that"
                    | "with"
                    | "have"
                    | "has"
                    | "having"
                    | "was"
                    | "were"
                    | "had"
                    | "if"
                    | "been"
                    | "being"
            )
        })
        .map(|word| {
            word.strip_suffix('s')
                .filter(|base| base.len() >= 4)
                .unwrap_or(word)
        })
        .collect()
}

fn similar(left: &str, right: &str) -> i32 {
    if left.trim() == right.trim() {
        return 1000;
    }
    let a = word_set(left);
    let b = word_set(right);
    let shared = a.intersection(&b).count() as i32;
    let diff = a.symmetric_difference(&b).count() as i32;
    if shared == 0 {
        0
    } else {
        100 + 10 * shared - 3 * diff
    }
}

fn unique_best(scores: impl IntoIterator<Item = i32>) -> Result<usize> {
    let scores: Vec<_> = scores.into_iter().collect();
    let top = scores
        .iter()
        .copied()
        .max()
        .filter(|score| *score > 0)
        .ok_or("unmapped-label")?;
    let best: Vec<_> = scores
        .iter()
        .enumerate()
        .filter_map(|(index, &score)| (score == top).then_some(index))
        .collect();
    match best.as_slice() {
        [index] => Ok(*index),
        _ => Err("ambiguous-label"),
    }
}

fn match_variable(graph: &Graph, label: &str, allowed: Mask) -> Result<usize> {
    unique_best(graph.names.iter().enumerate().map(|(node, name)| {
        if allowed & bit(node) != 0 {
            similar(label, name)
        } else {
            0
        }
    }))
}

fn match_axis(axis: [&str; 2], label: &str) -> Result<bool> {
    unique_best(axis.into_iter().map(|state| similar(state, label))).map(|state| state != 0)
}

fn pick_table<'a, 'b>(tables: &'a [Table<'b>], label: &str) -> Result<&'a Table<'b>> {
    unique_best(tables.iter().map(|table| similar(table.outcome, label)))
        .map(|index| &tables[index])
}

fn all_nodes(graph: &Graph) -> Mask {
    (1 << graph.names.len()) - 1
}

fn group_mask(graph: &Graph, labels: &str) -> Result<Mask> {
    if let Ok(node) = graph.variable(labels) {
        return Ok(bit(node));
    }
    split_list(labels).try_fold(0, |mask, label| {
        graph.variable(label).map(|node| mask | bit(node))
    })
}

#[derive(Debug)]
enum Query {
    FiniteScm {
        probabilities: Vec<Vec<f64>>,
        comparison: Comparison,
        outcome: usize,
        positive: bool,
    },
    Adjustment {
        x: usize,
        y: usize,
        methods: [Mask; 2],
        first: usize,
    },
    Collider {
        x: usize,
        y: usize,
        asserts_effect: bool,
    },
    Effect {
        kind: EffectKind,
        relations: Vec<Relation>,
        x: usize,
        y: usize,
        treated: bool,
        result_positive: bool,
        positive: bool,
    },
    Difference {
        causal: Option<f64>,
        association: Option<f64>,
        positive: bool,
        threshold: f64,
    },
    Counterfactual {
        probabilities: Vec<Vec<f64>>,
        observed: Binding,
        action: Binding,
        outcome: usize,
        expected: bool,
    },
}

impl Query {
    fn run(&self, graph: &Graph, enabled: bool) -> Result<bool> {
        match self {
            Self::FiniteScm {
                probabilities,
                comparison,
                outcome,
                positive,
            } => {
                let delta = compare_scm(graph, probabilities, *comparison, *outcome, enabled)?;
                Ok(if *positive {
                    delta > 1e-12
                } else {
                    delta < -1e-12
                })
            }
            Self::Adjustment {
                x,
                y,
                methods,
                first,
            } => {
                if !enabled {
                    return Ok(methods[*first].count_ones() < methods[1 - first].count_ones());
                }
                let valid = methods.map(|mask| graph.backdoor(*x, *y, mask));
                if valid[0] == valid[1] {
                    return Err("indistinguishable-methods");
                }
                Ok(valid[*first])
            }
            Self::Collider {
                x,
                y,
                asserts_effect,
            } => {
                if !enabled {
                    return Ok(*asserts_effect);
                }
                if graph.descendants(*x) & bit(*y) != 0 {
                    return Err("effect-size-unidentified");
                }
                Ok(!*asserts_effect)
            }
            Self::Effect {
                kind,
                relations,
                x,
                y,
                treated,
                result_positive,
                positive,
            } => {
                let raw = PublicEffects { graph, relations }
                    .evaluate(*kind, *x, *y, *treated, enabled)
                    .ok_or("unidentified-estimand")?;
                let signed = raw * if *result_positive { 1.0 } else { -1.0 };
                Ok(if *positive {
                    signed >= SOURCE_SIGN_THRESHOLD
                } else {
                    signed <= -SOURCE_SIGN_THRESHOLD
                })
            }
            Self::Difference {
                causal,
                association,
                positive,
                threshold,
            } => {
                let value =
                    if enabled { causal } else { association }.ok_or("unidentified-estimand")?;
                Ok(if *positive {
                    value >= *threshold
                } else {
                    value <= -*threshold
                })
            }
            Self::Counterfactual {
                probabilities,
                observed,
                action,
                outcome,
                expected,
            } => {
                let model = Scm::new(graph, probabilities.clone())?;
                let probability = if enabled {
                    model.worlds([EMPTY, EMPTY, *action], *observed, 0, *outcome)?
                } else {
                    let combined = Binding {
                        mask: observed.mask | action.mask,
                        ones: (observed.ones & !action.mask) | action.ones,
                    };
                    model.worlds([EMPTY; 3], combined, 0, *outcome)?
                };
                match *expected {
                    true => Ok(probability >= 1.0 - 1e-12),
                    false => Ok(probability <= 1e-12),
                }
            }
        }
    }
}

fn adjustment(graph: &Graph, info: &str, question: &str) -> Result<Query> {
    let (x, rest) = question
        .strip_prefix("to understand how ")
        .and_then(|q| q.split_once(" affects "))
        .ok_or("adjustment-question")?;
    let (y, choice) = rest
        .split_once(", is it more correct to use the method ")
        .ok_or("adjustment-question")?;
    let first = match choice {
        "1 than method 2?" => 0,
        "2 than method 1?" => 1,
        _ => return Err("adjustment-choice"),
    };
    let (method1, method2) = info
        .strip_prefix("method 1: ")
        .and_then(|s| s.split_once(". method 2: "))
        .ok_or("adjustment-methods")?;
    let method_set = |method: &str| {
        let method = method.trim_end_matches('.');
        if let Some((_, set)) = method.split_once(" case by case according to ") {
            group_mask(graph, set)
        } else if method.starts_with("we look directly at ") && method.ends_with(" in general") {
            Ok(0)
        } else {
            Err("adjustment-method")
        }
    };
    Ok(Query::Adjustment {
        x: graph.variable(x)?,
        y: graph.variable(y)?,
        methods: [method_set(method1)?, method_set(method2)?],
        first,
    })
}

fn association(question: &str, info: &str) -> Result<Query> {
    let (value, positive) = if let Some(text) = question.strip_prefix("is the chance of ") {
        let (outcome, treatment, positive) = match text.split_once(" larger when observing ") {
            Some((y, x)) => (y, x, true),
            None => text
                .split_once(" smaller when observing ")
                .map(|(y, x)| (y, x, false))
                .ok_or("association-question")?,
        };
        let treatment = treatment.trim_end_matches('?');
        let (prior, joint, other): (Vec<_>, Vec<_>, Vec<_>) = info
            .trim_end_matches('.')
            .split("%. ")
            .map(|clause| -> Result<_> {
                let (condition, label, probability) = starts_clause(clause)?;
                if !condition.is_empty() {
                    return Err("association-clause");
                }
                let value = probability
                    .trim_end_matches('%')
                    .parse::<u8>()
                    .map_err(|_| "probability-value")?;
                if value > 100 {
                    return Err("probability-value");
                }
                Ok((
                    label,
                    f64::from(value) / 100.0,
                    clause.starts_with("the overall probability of "),
                ))
            })
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .fold(
                (vec![], vec![], vec![]),
                |(mut prior, mut joint, mut other), (label, value, overall)| {
                    if overall && label == treatment {
                        prior.push(value);
                    } else if label == format!("{treatment} and {outcome}") {
                        joint.push(value);
                    } else if label.ends_with(&format!(" and {outcome}")) {
                        other.push(value);
                    }
                    (prior, joint, other)
                },
            );
        let ([prior], [joint], [other]) = (prior.as_slice(), joint.as_slice(), other.as_slice())
        else {
            return Err("association-table");
        };
        if *prior == 0.0 || *prior == 1.0 || joint > prior || *other > 1.0 - prior {
            return Err("inconsistent-probability");
        }
        (joint / prior - other / (1.0 - prior), positive)
    } else {
        let text = question
            .strip_prefix("is ")
            .and_then(|q| q.strip_suffix(" overall?"))
            .ok_or("marginal-question")?;
        let (event, alternative, positive) = match text.split_once(" more likely than ") {
            Some((a, b)) => (a, b, true),
            None => text
                .split_once(" less likely than ")
                .map(|(a, b)| (a, b, false))
                .ok_or("marginal-question")?,
        };
        let tables = read_tables(info)?;
        let mut matching = tables
            .iter()
            .filter(|t| t.outcome == event || t.outcome == alternative);
        let table = matching.next().ok_or("marginal-outcome")?;
        if matching.next().is_some() {
            return Err("marginal-outcome");
        }
        let mean = match table.axes.as_slice() {
            [] => table.values[0],
            [axis] => {
                let prior = tables
                    .iter()
                    .find(|t| t.axes.is_empty())
                    .ok_or("marginal-prior")?;
                if !match_axis(*axis, prior.outcome)? {
                    return Err("marginal-mapping");
                }
                table.values[0] * (1.0 - prior.values[0]) + table.values[1] * prior.values[0]
            }
            _ => return Err("marginal-table"),
        };
        (
            (mean - 0.5) * if table.outcome == event { 1.0 } else { -1.0 },
            positive,
        )
    };
    Ok(Query::Difference {
        causal: Some(value),
        association: Some(value),
        positive,
        threshold: SOURCE_SIGN_THRESHOLD,
    })
}

#[derive(Debug, Clone, Copy)]
enum EffectKind {
    Intervention,
    OnTreated,
    NaturalDirect(usize),
    NaturalIndirect(usize),
}

#[derive(Debug)]
struct Relation {
    target: usize,
    axes: Vec<usize>,
    values: Vec<f64>,
}

struct PublicEffects<'a> {
    graph: &'a Graph,
    relations: &'a [Relation],
}

impl PublicEffects<'_> {
    fn probability(&self, target: usize, evidence: Binding) -> Option<f64> {
        let relation = self.relations.iter().find(|r| {
            r.target == target
                && r.axes.iter().fold(0, |mask, &node| mask | bit(node)) == evidence.mask
        })?;
        let key = relation.axes.iter().fold(0, |index, &node| {
            (index << 1) | usize::from(evidence.ones & bit(node) != 0)
        });
        relation.values.get(key).copied()
    }

    fn observational_difference(&self, x: usize, y: usize) -> Option<f64> {
        Some(
            self.probability(y, EMPTY.with(x, true))?
                - self.probability(y, EMPTY.with(x, false))?,
        )
    }

    fn marginalize(
        &self,
        adjustment: usize,
        evidence: Binding,
        expression: impl Fn(Binding) -> Option<f64>,
    ) -> Option<f64> {
        let p = self.probability(adjustment, evidence)?;
        Some(
            (1.0 - p) * expression(EMPTY.with(adjustment, false))?
                + p * expression(EMPTY.with(adjustment, true))?,
        )
    }

    fn adjust(&self, x: usize, y: usize, factual: Option<bool>) -> Option<f64> {
        if self.graph.backdoor(x, y, 0) {
            return self.observational_difference(x, y);
        }
        for z in 0..self.graph.names.len() {
            if bit(z) & self.graph.latent != 0 || !self.graph.backdoor(x, y, bit(z)) {
                continue;
            }
            let weights = factual.map(|value| EMPTY.with(x, value)).unwrap_or(EMPTY);
            let candidate = self.marginalize(z, weights, |condition| {
                Some(
                    self.probability(y, condition.with(x, true))?
                        - self.probability(y, condition.with(x, false))?,
                )
            });
            if candidate.is_some() {
                return candidate;
            }
        }
        None
    }

    fn frontdoor(&self, x: usize, y: usize, factual: Option<bool>) -> Option<f64> {
        for z in 0..self.graph.names.len() {
            if bit(z) & self.graph.latent != 0 || !self.graph.frontdoor(x, y, z) {
                continue;
            }
            let m_change = self.observational_difference(x, z)?;
            let response_diff = |condition: Binding| {
                Some(
                    self.probability(y, condition.with(z, true))?
                        - self.probability(y, condition.with(z, false))?,
                )
            };
            let y_change = if let Some(factual) = factual {
                response_diff(EMPTY.with(x, factual))?
            } else {
                self.marginalize(x, EMPTY, response_diff)?
            };
            return Some(m_change * y_change);
        }
        None
    }

    fn natural_effect(&self, x: usize, y: usize, mediator: usize, direct: bool) -> Option<f64> {
        if self.graph.descendants(x) & bit(mediator) == 0
            || self.graph.descendants(mediator) & bit(y) == 0
        {
            return None;
        }
        let mut no_incoming = self.graph.parents.clone();
        no_incoming[mediator] = 0;
        if Graph::ancestors(&no_incoming, &self.graph.order, bit(y)) & bit(x) == 0 {
            return if direct {
                Some(0.0)
            } else {
                self.adjust(x, y, None)
                    .or_else(|| self.frontdoor(x, y, None))
            };
        }
        // Identify a single mediator only when there is no open backdoor into
        // either effect after conditioning on treatment for the mediator leg.
        if !self.graph.backdoor(x, y, 0)
            || !self.graph.backdoor(x, mediator, 0)
            || !self.graph.backdoor(mediator, y, bit(x))
        {
            return None;
        }
        if direct {
            self.marginalize(mediator, EMPTY.with(x, false), |condition| {
                Some(
                    self.probability(y, condition.with(x, true))?
                        - self.probability(y, condition.with(x, false))?,
                )
            })
        } else {
            let m_change = self.observational_difference(x, mediator)?;
            let y_change = self.probability(y, EMPTY.with(x, false).with(mediator, true))?
                - self.probability(y, EMPTY.with(x, false).with(mediator, false))?;
            Some(m_change * y_change)
        }
    }

    fn evaluate(
        &self,
        kind: EffectKind,
        x: usize,
        y: usize,
        treated: bool,
        enabled: bool,
    ) -> Option<f64> {
        if !enabled {
            return self.observational_difference(x, y);
        }
        match kind {
            EffectKind::Intervention => {
                if self.graph.descendants(x) & bit(y) == 0 {
                    return Some(0.0);
                }
                self.adjust(x, y, None)
                    .or_else(|| self.frontdoor(x, y, None))
            }
            EffectKind::OnTreated => {
                if self.graph.descendants(x) & bit(y) == 0 {
                    return Some(0.0);
                }
                self.adjust(x, y, Some(treated))
                    .or_else(|| self.frontdoor(x, y, Some(treated)))
            }
            EffectKind::NaturalDirect(mediator) => self.natural_effect(x, y, mediator, true),
            EffectKind::NaturalIndirect(mediator) => self.natural_effect(x, y, mediator, false),
        }
    }
}

fn resolve_effect_terms(
    graph: &Graph,
    tables: &[Table<'_>],
    x: usize,
    y: usize,
    x_label: &str,
    y_table: &Table<'_>,
) -> Result<Vec<Relation>> {
    let nodes = all_nodes(graph);
    tables
        .iter()
        .map(|table| {
            let target = if table.outcome == y_table.outcome {
                y
            } else if similar(table.outcome, x_label) >= 100 {
                x
            } else {
                match_variable(graph, table.outcome, nodes & !bit(y))?
            };
            let mut used = bit(target);
            let mut axes = Vec::new();
            for axis in &table.axes {
                let same_treatment = match_axis(*axis, x_label).is_ok();
                let node = if same_treatment && used & bit(x) == 0 {
                    x
                } else {
                    unique_best(graph.names.iter().enumerate().map(|(node, name)| {
                        if used & bit(node) != 0 {
                            0
                        } else {
                            similar(axis[0], name) + similar(axis[1], name)
                        }
                    }))?
                };
                axes.push(node);
                used |= bit(node);
            }
            Ok(Relation {
                target,
                axes,
                values: table.values.clone(),
            })
        })
        .collect()
}

fn effect(graph: &Graph, info: &str, question: &str) -> Result<Query> {
    let tables = read_tables(info)?;
    let nodes = all_nodes(graph) & !graph.latent;
    let (kind, x, y, y_table, x_label, treated, result_positive, positive) =
        if let Some(text) = question.strip_prefix("will ") {
            let text = text.trim_end_matches('?');
            let (treatment, outcome, positive) = match text.split_once(" increase the chance of ") {
                Some((x, y)) => (x, y, true),
                None => text
                    .split_once(" decrease the chance of ")
                    .map(|(x, y)| (x, y, false))
                    .ok_or("effect-question")?,
            };
            let y_table = pick_table(&tables, outcome)?;
            let y = match_variable(graph, outcome, nodes)?;
            let x = match_variable(graph, treatment, nodes & !bit(y))?;
            let axis = y_table
                .axes
                .iter()
                .copied()
                .find(|axis| match_axis(*axis, treatment).is_ok())
                .ok_or("treatment-axis")?;
            let treated = match_axis(axis, treatment)?;
            (
                EffectKind::Intervention,
                x,
                y,
                y_table,
                treatment,
                treated,
                treated,
                positive,
            )
        } else if let Some(text) = question.strip_prefix("for ") {
            let (factual, query) = text.split_once(", would it be ").ok_or("effect-question")?;
            let (positive, description) =
                if let Some(text) = query.strip_prefix("more likely to see ") {
                    (true, text)
                } else {
                    (
                        false,
                        query
                            .strip_prefix("less likely to see ")
                            .ok_or("effect-question")?,
                    )
                };
            let y_table = pick_table(&tables, description)?;
            if !description.starts_with(y_table.outcome) || !description.ends_with('?') {
                return Err("outcome-label");
            }
            let y = match_variable(graph, y_table.outcome, nodes)?;
            let x = match_variable(graph, factual, nodes & !bit(y))?;
            let axis = tables
                .iter()
                .flat_map(|table| &table.axes)
                .copied()
                .find(|axis| match_axis(*axis, factual).is_ok())
                .ok_or("treatment-axis")?;
            let treated = match_axis(axis, factual)?;
            let alternative = &description[y_table.outcome.len()..description.len() - 1];
            if match_axis(axis, alternative)? == treated {
                return Err("treatment-alternative");
            }
            (
                EffectKind::OnTreated,
                x,
                y,
                y_table,
                factual,
                treated,
                !treated,
                positive,
            )
        } else {
            let (text, mediators, direct) = if let Some(text) =
                question.strip_prefix("if we disregard the mediation effect through ")
            {
                let (mediators, text) = text.split_once(", would ").ok_or("mediator-question")?;
                (text.trim_end_matches('?'), mediators, true)
            } else {
                let (text, mediators) = question
                    .strip_prefix("does ")
                    .and_then(|q| q.trim_end_matches('?').rsplit_once(" through "))
                    .ok_or("mediator-question")?;
                (text, mediators, false)
            };
            let (treatment, outcome, positive) = match text.split_once(" positively affect ") {
                Some((x, y)) => (x, y, true),
                None => text
                    .split_once(" negatively affect ")
                    .map(|(x, y)| (x, y, false))
                    .ok_or("mediator-question")?,
            };
            let x = graph.variable(treatment)?;
            let y = graph.variable(outcome)?;
            let mediator = graph
                .variable(mediators)
                .map_err(|_| "multiple-or-unmapped-mediators")?;
            let y_table = pick_table(&tables, outcome)?;
            let kind = if direct {
                EffectKind::NaturalDirect(mediator)
            } else {
                EffectKind::NaturalIndirect(mediator)
            };
            (kind, x, y, y_table, treatment, true, true, positive)
        };
    let relations = resolve_effect_terms(graph, &tables, x, y, x_label, y_table)?;
    Ok(Query::Effect {
        kind,
        relations,
        x,
        y,
        treated,
        result_positive,
        positive,
    })
}

fn negative_phrase(phrase: &str) -> bool {
    phrase.split(|c: char| !c.is_alphanumeric()).any(|word| {
        matches!(
            word,
            "not" | "no" | "never" | "without" | "absent" | "didnt" | "doesnt"
        )
    })
}

fn event_value(phrase: &str, variable: &str) -> Result<bool> {
    if similar(phrase, variable) == 0 {
        return Err("unmapped-event");
    }
    Ok(!negative_phrase(phrase))
}

fn deterministic(graph: &Graph, info: &str, question: &str) -> Result<Query> {
    let (outcome, actions) = question
        .strip_prefix("would ")
        .and_then(|text| text.trim_end_matches('?').split_once(" if "))
        .ok_or("counterfactual-question")?;
    let (action, original) = actions
        .split_once(" instead of ")
        .ok_or("counterfactual-action")?;
    let all = all_nodes(graph);
    let x = unique_best(
        graph
            .names
            .iter()
            .map(|name| similar(action, name) + similar(original, name)),
    )?;
    let y = match_variable(graph, outcome, all & !bit(x))?;
    let action_value = event_value(action, &graph.names[x])?;
    let original_value = event_value(original, &graph.names[x])?;
    if action_value == original_value {
        return Err("unresolved-counterfactual-polarity");
    }
    let expected = event_value(outcome, &graph.names[y])?;
    let info = info
        .strip_prefix("we know that ")
        .ok_or("counterfactual-mechanism")?
        .trim_end_matches('.');
    let (mechanisms, observation) = info
        .rsplit_once(". we observed ")
        .map_or((info, ""), |(a, b)| (a, b));
    let mut observed = EMPTY;
    if !observation.is_empty() {
        for phrase in split_list(observation) {
            let variable = match_variable(graph, phrase, all & !observed.mask)?;
            observed = observed.with(variable, event_value(phrase, &graph.names[variable])?);
        }
    }
    let mut probabilities = graph
        .parents
        .iter()
        .map(|&parents| if parents == 0 { vec![0.5] } else { Vec::new() })
        .collect::<Vec<_>>();
    let mechanisms = mechanisms.replace(", and we know that ", ". ");
    for relation in mechanisms.split(". ") {
        let (conditions, effects) = relation
            .split_once(" causes ")
            .ok_or("counterfactual-mechanism")?;
        let disjunction = conditions.contains(" or ");
        let connective = if disjunction { " or " } else { " and " };
        let mut conditions_mask = 0;
        for phrase in conditions.split(connective) {
            let variable = match_variable(graph, phrase, all & !conditions_mask)?;
            if !event_value(phrase, &graph.names[variable])? {
                return Err("negative-mechanism-antecedent");
            }
            conditions_mask |= bit(variable);
        }
        let candidate_targets =
            graph
                .parents
                .iter()
                .enumerate()
                .fold(0, |mask, (node, &parents)| {
                    if parents == conditions_mask && probabilities[node].is_empty() {
                        mask | bit(node)
                    } else {
                        mask
                    }
                });
        for phrase in split_list(effects) {
            let variable = match_variable(graph, phrase, candidate_targets)?;
            if !probabilities[variable].is_empty() {
                return Err("duplicate-mechanism");
            }
            let positive = event_value(phrase, &graph.names[variable])?;
            let rows = 1 << conditions_mask.count_ones();
            probabilities[variable] = (0..rows)
                .map(|index| {
                    let enabled = if disjunction {
                        index > 0
                    } else {
                        index == rows - 1
                    };
                    f64::from(enabled == positive)
                })
                .collect();
        }
    }
    Scm::new(graph, probabilities.clone())?;
    Ok(Query::Counterfactual {
        probabilities,
        observed,
        action: EMPTY.with(x, action_value),
        outcome: y,
        expected,
    })
}

fn collider(graph: &Graph, info: &str, question: &str) -> Result<Query> {
    let (sample, effect) = question
        .strip_prefix("if we look at ")
        .and_then(|q| q.trim_end_matches('?').split_once(", does it mean that "))
        .ok_or("collider-question")?;
    let (treatment, outcome, asserts_effect) = match effect.split_once(" does not affect ") {
        Some((x, y)) => (x, y, false),
        None => effect
            .split_once(" affects ")
            .map(|(x, y)| (x, y, true))
            .ok_or("collider-question")?,
    };
    let fact_prefix =
        format!("for {sample}, the correlation between {treatment} and {outcome} is ");
    let correlation = info
        .strip_prefix(&fact_prefix)
        .and_then(|s| s.strip_suffix('.'))
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|value| (-1.0..=1.0).contains(value))
        .ok_or("collider-fact")?;
    if correlation == 0.0 {
        return Err("no-reported-association");
    }
    let nodes = all_nodes(graph) & !graph.latent;
    let x = match_variable(graph, treatment, nodes)?;
    let y = match_variable(graph, outcome, nodes & !bit(x))?;
    let colliders = graph
        .parents
        .iter()
        .enumerate()
        .fold(0, |mask, (node, &parents)| {
            if parents & (bit(x) | bit(y)) == (bit(x) | bit(y)) {
                mask | bit(node)
            } else {
                mask
            }
        });
    match_variable(graph, sample, colliders)?;
    Ok(Query::Collider {
        x,
        y,
        asserts_effect,
    })
}

fn parse_query(graph: &Graph, info: &str, question: &str) -> Result<Query> {
    if info.starts_with("independent shared-uniform disturbances. mechanisms: ") {
        finite_scm(question, graph, info)
    } else if question.starts_with("to understand how ") {
        adjustment(graph, info, question)
    } else if question.contains(" instead of ") {
        deterministic(graph, info, question)
    } else if question.contains(", does it mean that ") {
        collider(graph, info, question)
    } else if question.starts_with("is ") {
        association(question, info)
    } else {
        effect(graph, info, question)
    }
}

fn answer(result: Result<bool>) -> String {
    match result {
        Ok(true) => "yes".to_owned(),
        Ok(false) => "no".to_owned(),
        Err(error) => format!("error:{error}"),
    }
}

fn solve(input: &str, association_first: bool) -> (String, String, String) {
    let fields: Vec<_> = input.split('\0').collect();
    let [background, given_info, question] = fields.as_slice() else {
        return (
            "error:projection".to_owned(),
            "error:projection".to_owned(),
            String::new(),
        );
    };
    let parsed = Graph::parse(&background.to_lowercase()).and_then(|graph| {
        parse_query(&graph, &given_info.to_lowercase(), &question.to_lowercase())
            .map(|query| (graph, query))
    });
    match parsed {
        Ok((graph, query)) => {
            let first = answer(query.run(&graph, !association_first));
            let second = answer(query.run(&graph, association_first));
            let parsed = format!("{graph:?} {query:?}");
            if association_first {
                (second, first, parsed)
            } else {
                (first, second, parsed)
            }
        }
        Err(error) => (answer(Err(error)), answer(Err(error)), String::new()),
    }
}

fn main() -> io::Result<()> {
    let mut packet = String::new();
    io::stdin()
        .take((MAX_REQUEST + 1) as u64)
        .read_to_string(&mut packet)?;
    if packet.len() > MAX_REQUEST {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "oversize request",
        ));
    }
    let association_first = match std::env::args().nth(1).as_deref() {
        None | Some("causal-first") => false,
        Some("association-first") => true,
        Some(_) => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "unknown arm ordering",
            ));
        }
    };
    let (enabled, disabled, parse) = solve(&packet, association_first);
    println!("{enabled}\n{disabled}\n{parse}");
    Ok(())
}

#[derive(Debug, Clone, Copy)]
enum Comparison {
    Association {
        first: Binding,
        second: Binding,
    },
    Intervention {
        first: Binding,
        second: Binding,
    },
    Counterfactual {
        action: Binding,
        factual: Binding,
        population_baseline: bool,
    },
}

fn factual_substitution(factual: Binding, alternative: Binding) -> Binding {
    Binding {
        mask: factual.mask | alternative.mask,
        ones: (factual.ones & !alternative.mask) | alternative.ones,
    }
}

fn finite_scm(query: &str, graph: &Graph, info: &str) -> Result<Query> {
    let models = info
        .strip_prefix("independent shared-uniform disturbances. mechanisms: ")
        .ok_or("scm-header")?;
    let mut probabilities = vec![Vec::new(); graph.names.len()];
    for row in models.split("; ") {
        let (name, relation) = row.split_once(" | ").ok_or("scm-mechanism")?;
        let (parents, values) = relation.split_once(" = ").ok_or("scm-mechanism")?;
        let node = graph.variable(name)?;
        if !probabilities[node].is_empty() {
            return Err("duplicate-mechanism");
        }
        let parents = if parents == "-" {
            Vec::new()
        } else {
            parents
                .split(',')
                .map(|name| graph.variable(name.trim()))
                .collect::<Result<Vec<_>>>()?
        };
        let parent_mask = parents.iter().fold(0, |mask, &p| mask | bit(p));
        if parents.len() != parent_mask.count_ones() as usize || parent_mask != graph.parents[node]
        {
            return Err("scm-parent-mismatch");
        }
        let values = values
            .split(' ')
            .map(|percent| {
                percent
                    .parse::<u8>()
                    .ok()
                    .filter(|&p| p <= 100)
                    .map(|p| f64::from(p) / 100.0)
                    .ok_or("scm-probability")
            })
            .collect::<Result<Vec<_>>>()?;
        if values.len() != 1 << parents.len() {
            return Err("scm-table-shape");
        }
        // Canonicalize rows from the declared order to ascending graph indices.
        let sorted = (0..graph.names.len())
            .filter(|&p| parent_mask & bit(p) != 0)
            .collect::<Vec<_>>();
        probabilities[node] = (0..values.len())
            .map(|index| {
                let world = sorted
                    .iter()
                    .enumerate()
                    .fold(0, |mask, (position, &parent)| {
                        let value = index >> (sorted.len() - 1 - position) & 1;
                        mask | if value == 1 { bit(parent) } else { 0 }
                    });
                let row = parents.iter().fold(0, |index, &parent| {
                    (index << 1) | usize::from(world & bit(parent) != 0)
                });
                values[row]
            })
            .collect();
    }
    Scm::new(graph, probabilities.clone())?;
    let (kind, rest) = query.split_once(' ').ok_or("scm-question")?;
    let (body, positive) = if let Some(body) = rest.strip_suffix(" increases?") {
        (body, true)
    } else {
        (
            rest.strip_suffix(" decreases?").ok_or("scm-direction")?,
            false,
        )
    };
    let bind = |assignments: &str| {
        assignments
            .split(',')
            .try_fold(EMPTY, |binding, assignment| {
                let (name, value) = assignment.split_once('=').ok_or("scm-binding")?;
                let variable = graph.variable(name.trim())?;
                let value = match value.trim() {
                    "0" => false,
                    "1" => true,
                    _ => return Err("scm-binding"),
                };
                if binding.mask & bit(variable) != 0 {
                    return Err("duplicate-binding");
                }
                Ok(binding.with(variable, value))
            })
    };
    let (outcome, comparison) = match kind {
        "association" | "intervention" => {
            let (outcome, arms) = body
                .split_once(if kind == "association" {
                    " given "
                } else {
                    " under "
                })
                .ok_or("scm-comparison")?;
            let (first, second) = arms.split_once(" versus ").ok_or("scm-comparison")?;
            let first = bind(first)?;
            let second = bind(second)?;
            if first.mask != second.mask || first.ones == second.ones {
                return Err("scm-comparison");
            }
            let comparison = if kind == "association" {
                Comparison::Association { first, second }
            } else {
                Comparison::Intervention { first, second }
            };
            (outcome, comparison)
        }
        "counterfactual" => {
            let (outcome, action) = body.split_once(" under ").ok_or("scm-comparison")?;
            let (action, factual) = action.split_once(" versus ").ok_or("scm-comparison")?;
            let (population_baseline, factual) =
                if let Some(factual) = factual.strip_prefix("factual given ") {
                    (false, factual)
                } else {
                    (
                        true,
                        factual
                            .strip_prefix("population given ")
                            .ok_or("scm-comparison")?,
                    )
                };
            (
                outcome,
                Comparison::Counterfactual {
                    action: bind(action)?,
                    factual: bind(factual)?,
                    population_baseline,
                },
            )
        }
        _ => return Err("scm-question"),
    };
    Ok(Query::FiniteScm {
        probabilities,
        comparison,
        outcome: graph.variable(outcome)?,
        positive,
    })
}

fn compare_scm(
    graph: &Graph,
    probabilities: &[Vec<f64>],
    comparison: Comparison,
    outcome: usize,
    enabled: bool,
) -> Result<f64> {
    let model = Scm::new(graph, probabilities.to_vec())?;
    let observe = |given| model.worlds([EMPTY; 3], given, 0, outcome);
    let intervene = |action, factual| model.worlds([EMPTY, EMPTY, action], factual, 0, outcome);
    let (first, second) = match comparison {
        Comparison::Association { first, second } => (observe(first)?, observe(second)?),
        Comparison::Intervention { first, second } if enabled => {
            (intervene(first, EMPTY)?, intervene(second, EMPTY)?)
        }
        Comparison::Intervention { first, second } => (observe(first)?, observe(second)?),
        Comparison::Counterfactual {
            action,
            factual,
            population_baseline,
        } if enabled => {
            let first = intervene(action, factual)?;
            let second = if population_baseline {
                intervene(action, EMPTY)?
            } else {
                observe(factual)?
            };
            (first, second)
        }
        Comparison::Counterfactual {
            action,
            factual,
            population_baseline,
        } => {
            let first = observe(factual_substitution(factual, action))?;
            let second = if population_baseline {
                observe(action)?
            } else {
                observe(factual)?
            };
            (first, second)
        }
    };
    Ok(first - second)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn graph(edges: &str) -> Graph {
        Graph::parse(&format!("causal relationships: {edges}")).unwrap()
    }

    fn almost(actual: f64, expected: f64) {
        assert!((actual - expected).abs() < 1e-12, "{actual} != {expected}");
    }

    #[test]
    fn observational_reversal_and_same_unit() {
        let graph = graph("z has a direct effect on x and y. x has a direct effect on y.");
        let [x, y] = ["x", "y"].map(|name| graph.variable(name).unwrap());
        let model = Scm::new(
            &graph,
            vec![vec![0.1, 0.9], vec![0.2, 0.9, 0.1, 0.8], vec![0.5]],
        )
        .unwrap();
        let factual = EMPTY.with(x, true);
        let absent = EMPTY.with(x, false);
        almost(model.worlds([EMPTY; 3], factual, 0, y).unwrap(), 0.73);
        almost(
            model.worlds([EMPTY, EMPTY, absent], EMPTY, 0, y).unwrap(),
            0.55,
        );
        almost(
            model.worlds([EMPTY, EMPTY, factual], EMPTY, 0, y).unwrap(),
            0.45,
        );
        almost(
            model.worlds([EMPTY, EMPTY, absent], factual, 0, y).unwrap(),
            0.83,
        );
    }

    #[test]
    fn nested_worlds_require_a_shared_disturbance() {
        let graph = graph("x has a direct effect on m and y. m has a direct effect on y.");
        let [x, m, y] = ["x", "m", "y"].map(|name| graph.variable(name).unwrap());
        let model = Scm::new(
            &graph,
            vec![vec![0.2, 0.8], vec![0.5], vec![0.1, 0.3, 0.4, 0.6]],
        )
        .unwrap();
        let one = EMPTY.with(x, true);
        let zero = EMPTY.with(x, false);
        almost(
            model.worlds([EMPTY, zero, zero], EMPTY, bit(m), y).unwrap(),
            0.16,
        );
        almost(
            model.worlds([EMPTY, zero, one], EMPTY, bit(m), y).unwrap(),
            0.36,
        );
        almost(
            model.worlds([EMPTY, one, zero], EMPTY, bit(m), y).unwrap(),
            0.34,
        );
        let factual = EMPTY.with(x, true).with(m, false);
        almost(
            model.worlds([EMPTY, EMPTY, zero], factual, 0, m).unwrap(),
            0.0,
        );
        almost(
            model.worlds([EMPTY, EMPTY, zero], EMPTY, 0, m).unwrap(),
            0.2,
        );
    }

    #[test]
    fn backdoor_is_sensitive_to_opening_and_closing_paths() {
        let confounded = graph("z has a direct effect on x and y. x has a direct effect on y.");
        let collision = graph("x has a direct effect on y and z. y has a direct effect on z.");
        for (first, graph) in [(false, confounded), (true, collision)] {
            let [x, y, z] = ["x", "y", "z"].map(|name| graph.variable(name).unwrap());
            assert_eq!(graph.backdoor(x, y, 0), first);
            assert_eq!(graph.backdoor(x, y, bit(z)), !first);
        }
    }

    #[test]
    fn frontdoor_requires_blocking_every_directed_path() {
        let edges = "u has a direct effect on x and y. x has a direct effect on m. m has a direct effect on y. u is unobserved.";
        let allowed = graph(edges);
        let rejected = graph(&edges.replace("effect on m.", "effect on m and y."));
        for (expected, graph) in [(true, allowed), (false, rejected)] {
            let [x, y, m] = ["x", "y", "m"].map(|name| graph.variable(name).unwrap());
            assert_eq!(graph.frontdoor(x, y, m), expected);
        }
    }

    #[test]
    fn reject_impossible_evidence_and_cycles() {
        assert_eq!(
            Graph::parse(
                "causal relationships: x has a direct effect on y. y has a direct effect on x."
            )
            .unwrap_err(),
            "cyclic-graph"
        );
        let graph = graph("x has a direct effect on y.");
        let x = graph.variable("x").unwrap();
        let model = Scm::new(&graph, vec![vec![0.0], vec![0.1, 0.9]]).unwrap();
        assert_eq!(
            model.worlds([EMPTY; 3], EMPTY.with(x, true), 0, x),
            Err("impossible-factual")
        );
    }

    #[test]
    fn paired_counterfactual_flips_and_renaming() {
        for (x, y, z) in [("zob", "yea", "mun"), ("ular", "quig", "fep")] {
            let background = format!(
                "causal relationships: {z} has a direct effect on {x} and {y}. {x} has a direct effect on {y}."
            );
            let question = format!("would an individual is {y} if not {x} instead of {x}?");
            let conjunction = format!(
                "we know that {z} causes {x}. {z} and {x} causes {y}. we observed an individual is {z}."
            );
            let disjunction = conjunction.replace(&format!("{z} and {x}"), &format!("{z} or {x}"));
            let original = format!("{background}\0{conjunction}\0{question}");
            let a = solve(&original, false);
            assert_eq!(a, solve(&original, true));
            let b = solve(&format!("{background}\0{disjunction}\0{question}"), false);
            assert_eq!(a.0, "no");
            assert_eq!(b.0, "yes");
            assert_eq!(a.1, "error:impossible-factual");
            assert_eq!(b.1, "error:impossible-factual");
        }
    }
}
