use super::expression::{
    ARITHMETIC, COMPARISONS, Case, Choices, DOMAIN_SIZE, EvalError, Example, Expression,
    FIXED_ARITHMETIC, Operator, TruthTable, VALUES, bits, point,
};
use super::stream::Stream;
use super::{Grouping, Identity, Oracle, Request, Result, digest, hash_parts, hex};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashSet};

// Prospective X-16 v1.1 development registration. The root grouping erases
// variable names and literal values, sorts operand and arm shapes, and merges
// fixed operators by sum, product, extremum, order or equality family. The
// projected grouping also erases slot numbering and alternative order. Exact
// semantics grouping hashes the sorted set of all unique 81-value pool tables.
// All three grouping sets are shared in train, matched-dev, shifted-dev order.
const DEV_SEED: &[u8] = b"x16-v1.1/dev/2026-11-18";
const ID_DOMAIN: &[u8] = b"violet/X-16/v1/case-id\0";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Stratum {
    Matched,
    Shift,
}

impl Stratum {
    pub fn name(self) -> &'static str {
        match self {
            Self::Matched => "matched",
            Self::Shift => "shift",
        }
    }
}

#[derive(Default)]
pub struct Seen {
    admitted: GroupingSet,
    historical: GroupingSet,
    ids: HashSet<String>,
}

impl Seen {
    pub fn insert_historical(&mut self, identity: &Grouping) -> bool {
        self.historical.insert(identity)
    }
}

#[derive(Default)]
struct GroupingSet {
    root: HashSet<String>,
    projection: HashSet<String>,
    behavior: HashSet<String>,
}

impl GroupingSet {
    fn insert(&mut self, grouping: &Grouping) -> bool {
        self.root.insert(grouping.root.clone())
            && self.projection.insert(grouping.projection.clone())
            && self.behavior.insert(grouping.behavior.clone())
    }
}

#[derive(Default, Serialize)]
struct Exclusions {
    root: usize,
    projection: usize,
    behavior: usize,
    overflow: usize,
}

#[derive(Default, Serialize)]
pub struct Counts {
    roots: usize,
    exclusions: Exclusions,
    historical_exclusions: Exclusions,
    unique_valid: usize,
    ambiguous: usize,
    all_valid: usize,
}

pub struct Block {
    pub rows: Vec<Row>,
    pub counts: BTreeMap<&'static str, Counts>,
}

pub struct Row {
    pub request: Request,
    pub oracle: Oracle,
    pub identity: Identity,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Direction {
    Left,
    Right,
    TestLeft,
    TestRight,
    Then,
    Else,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SlotKind {
    Value,
    Arithmetic,
    Comparison,
}

struct Site {
    path: Vec<Direction>,
    kind: SlotKind,
    original: String,
}

fn pick<'a, T>(stream: &mut Stream, options: &'a [T]) -> &'a T {
    &options[stream.index(options.len())]
}

fn atom(stream: &mut Stream) -> Expression {
    Expression::atom(pick(stream, VALUES))
}

fn expression(stream: &mut Stream, operators: usize, may_branch: bool) -> Expression {
    if operators == 0 {
        return atom(stream);
    }
    if may_branch && operators >= 3 && stream.index(5) == 0 {
        let true_size = stream.index(operators - 1);
        let op = Operator::fixed(pick(stream, COMPARISONS));
        return Expression::branch(
            op,
            atom(stream),
            atom(stream),
            expression(stream, true_size, false),
            expression(stream, operators - true_size - 1, false),
        );
    }
    let left_size = stream.index(operators);
    let op = Operator::fixed(pick(stream, FIXED_ARITHMETIC));
    Expression::binary(
        op,
        expression(stream, left_size, may_branch),
        expression(stream, operators - left_size - 1, may_branch),
    )
}

fn make_root(stream: &mut Stream, stratum: Stratum) -> Expression {
    if stratum == Stratum::Matched {
        let size = 5 + stream.index(4);
        return expression(stream, size, true);
    }
    let op = Operator::fixed(pick(stream, COMPARISONS));
    let left = atom(stream);
    let right = atom(stream);
    let yes_size = 2 + stream.index(2);
    let yes = expression(stream, yes_size, false);
    let no_size = 2 + stream.index(2);
    let no = expression(stream, no_size, false);
    let inner = Expression::branch(op, left, right, yes, no);
    let outside_size = 2 + stream.index(2);
    let outside = expression(stream, outside_size, false);
    let mut arms = [inner, outside];
    stream.shuffle(&mut arms);
    let [yes, no] = arms;
    let outer_op = Operator::fixed(pick(stream, COMPARISONS));
    let test_size = stream.index(3);
    Expression::branch(
        outer_op,
        expression(stream, test_size, false),
        atom(stream),
        yes,
        no,
    )
}

fn add_sites(root: &Expression, path: &mut Vec<Direction>, sites: &mut Vec<Site>) {
    let mut add_site = |kind, original| {
        sites.push(Site {
            path: path.clone(),
            kind,
            original,
        })
    };
    match root {
        Expression::X | Expression::Y | Expression::Literal { .. } => {
            add_site(SlotKind::Value, root.template());
        }
        Expression::Binary {
            op: Operator::Fixed { fixed },
            left,
            right,
        } => {
            if ARITHMETIC.contains(&fixed.as_str()) {
                add_site(SlotKind::Arithmetic, fixed.clone());
            }
            for (direction, child) in [(Direction::Left, left), (Direction::Right, right)] {
                path.push(direction);
                add_sites(child, path, sites);
                path.pop();
            }
        }
        Expression::Branch {
            test,
            then,
            otherwise,
        } => {
            let Operator::Fixed { fixed } = &test.op else {
                unreachable!("unmasked comparison")
            };
            add_site(SlotKind::Comparison, fixed.clone());
            for (direction, child) in [
                (Direction::TestLeft, &test.left),
                (Direction::TestRight, &test.right),
                (Direction::Then, then),
                (Direction::Else, otherwise),
            ] {
                path.push(direction);
                add_sites(child, path, sites);
                path.pop();
            }
        }
        _ => unreachable!("root has no slots before projection"),
    }
}

fn site_at<'a>(mut ast: &'a mut Expression, path: &[Direction]) -> &'a mut Expression {
    for direction in path {
        ast = match (direction, ast) {
            (Direction::Left, Expression::Binary { left, .. }) => left,
            (Direction::Right, Expression::Binary { right, .. }) => right,
            (Direction::TestLeft, Expression::Branch { test, .. }) => &mut test.left,
            (Direction::TestRight, Expression::Branch { test, .. }) => &mut test.right,
            (Direction::Then, Expression::Branch { then, .. }) => then,
            (Direction::Else, Expression::Branch { otherwise, .. }) => otherwise,
            _ => unreachable!("site path must come from this tree"),
        };
    }
    ast
}

fn project(
    stream: &mut Stream,
    root: &Expression,
    stratum: Stratum,
) -> (Expression, Choices, usize) {
    let mut sites = Vec::new();
    add_sites(root, &mut Vec::new(), &mut sites);
    let min_slots = if stratum == Stratum::Shift { 5 } else { 3 };
    let count = min_slots + stream.index(2);
    let mut chosen = Vec::with_capacity(count);
    if stratum == Stratum::Shift {
        // Both comparisons and at least one edit in each outer arm are mandatory.
        chosen.extend(
            sites
                .iter()
                .enumerate()
                .filter_map(|(index, site)| (site.kind == SlotKind::Comparison).then_some(index)),
        );
        for arm in [Direction::Then, Direction::Else] {
            let eligible: Vec<_> = sites
                .iter()
                .enumerate()
                .filter_map(|(index, site)| {
                    (site.path.first() == Some(&arm) && site.kind != SlotKind::Comparison)
                        .then_some(index)
                })
                .collect();
            chosen.push(*pick(stream, &eligible));
        }
    }
    let eligible: Vec<_> = (0..sites.len())
        .filter(|index| !chosen.contains(index))
        .collect();
    chosen.extend(
        stream
            .sample(eligible.len(), count - chosen.len())
            .into_iter()
            .map(|index| eligible[index]),
    );
    stream.shuffle(&mut chosen);

    let mut ast = root.clone();
    let mut choices = Vec::with_capacity(count);
    let mut original_mask = 0;
    for (slot, index) in chosen.into_iter().enumerate() {
        let site = &sites[index];
        let tokens = match site.kind {
            SlotKind::Value => VALUES,
            SlotKind::Arithmetic => ARITHMETIC,
            SlotKind::Comparison => COMPARISONS,
        };
        let alternatives: BTreeSet<_> = tokens
            .iter()
            .copied()
            .filter(|token| *token != site.original)
            .collect();
        let alternate = alternatives
            .iter()
            .nth(stream.index(alternatives.len()))
            .unwrap();
        let mut pair = [site.original.clone(), (*alternate).into()];
        stream.shuffle(&mut pair);
        original_mask = (original_mask << 1) | usize::from(pair[1] == site.original);
        choices.push(pair);

        let node = site_at(&mut ast, &site.path);
        match (site.kind, node) {
            (SlotKind::Value, node) => *node = Expression::ValueSlot { slot },
            (SlotKind::Arithmetic, Expression::Binary { op, .. }) => *op = Operator::slot(slot),
            (SlotKind::Comparison, Expression::Branch { test, .. }) => {
                test.op = Operator::slot(slot)
            }
            _ => unreachable!("site kind must come from this tree"),
        }
    }
    (ast, choices, original_mask)
}

pub fn pool_tables(
    ast: &Expression,
    choices: &[[String; 2]],
) -> std::result::Result<Vec<TruthTable>, EvalError> {
    (0..1 << choices.len())
        .map(|mask| ast.truth_table(choices, mask))
        .collect()
}

pub fn valid_bits(pool: &[TruthTable], expected: &TruthTable, width: usize) -> Vec<String> {
    pool.iter()
        .enumerate()
        .filter(|(_, table)| *table == expected)
        .map(|(mask, _)| bits(mask, width))
        .collect()
}

fn generate_stratum(
    name: &str,
    stratum: Stratum,
    total: usize,
    seen: &mut Seen,
    rows: &mut Vec<Row>,
) -> Result<Counts> {
    let namespace = format!("{name}/{}", stratum.name());
    let mut program = Stream::for_purpose(DEV_SEED, &format!("{namespace}/program"));
    let mut edits = Stream::for_purpose(DEV_SEED, &format!("{namespace}/choices"));
    let mut examples = Stream::for_purpose(DEV_SEED, &format!("{namespace}/example-index"));
    let mut identifiers = Stream::for_purpose(DEV_SEED, &format!("{namespace}/id"));
    let mut counts = Counts::default();
    for _ in 0..=100 * total {
        let indices = examples.sample(DOMAIN_SIZE, 4);
        let id = hex(&hash_parts(&[ID_DOMAIN, &identifiers.identifier_bytes()])[..12]);
        let root = make_root(&mut program, stratum);
        let (ast, choices, original_mask) = project(&mut edits, &root, stratum);
        let root_key = digest(&root.shape(&[]))?;
        let projection_key = digest(&ast.shape(&choices))?;
        if seen.historical.root.contains(&root_key) {
            counts.historical_exclusions.root += 1;
            continue;
        }
        if seen.admitted.root.contains(&root_key) {
            counts.exclusions.root += 1;
            continue;
        }
        if seen.historical.projection.contains(&projection_key) {
            counts.historical_exclusions.projection += 1;
            continue;
        }
        if seen.admitted.projection.contains(&projection_key) {
            counts.exclusions.projection += 1;
            continue;
        }
        let (expected, pool) = match root
            .truth_table(&[], 0)
            .and_then(|expected| pool_tables(&ast, &choices).map(|pool| (expected, pool)))
        {
            Ok(tables) => tables,
            Err(EvalError::Overflow) => {
                counts.exclusions.overflow += 1;
                continue;
            }
            Err(error) => return Err(error.into()),
        };
        let behaviors: BTreeSet<_> = pool.iter().map(|table| table.as_slice()).collect();
        let behavior_key = digest(&behaviors)?;
        if seen.historical.behavior.contains(&behavior_key) {
            counts.historical_exclusions.behavior += 1;
            continue;
        }
        if seen.admitted.behavior.contains(&behavior_key) {
            counts.exclusions.behavior += 1;
            continue;
        }
        let original_bits = bits(original_mask, choices.len());
        let valid_bits = valid_bits(&pool, &expected, choices.len());
        if !valid_bits.contains(&original_bits) {
            return Err("projection removed original assignment".into());
        }
        let public_examples = std::array::from_fn(|example| {
            let index = indices[example];
            let (x, y) = point(index);
            Example {
                x,
                y,
                value: expected[index],
            }
        });
        let case = Case::new(ast, choices, public_examples);
        case.validate()?;
        if !seen.ids.insert(id.clone()) {
            return Err("duplicate opaque identifier".into());
        }
        counts.roots += 1;
        counts.unique_valid += usize::from(valid_bits.len() == 1);
        counts.ambiguous += usize::from(valid_bits.len() > 1);
        counts.all_valid += usize::from(valid_bits.len() == pool.len());
        let identity = Grouping {
            root: root_key,
            projection: projection_key,
            behavior: behavior_key,
        };
        if !seen.admitted.insert(&identity) {
            return Err("duplicate admitted grouping".into());
        }
        rows.push(Row {
            request: Request {
                id: id.clone(),
                case: case.clone(),
            },
            oracle: Oracle {
                id: id.clone(),
                case,
                expected: expected.to_vec(),
                original_bits,
                valid_bits,
                stratum: stratum.name(),
                fixture_id: None,
            },
            identity: Identity {
                id,
                stratum: stratum.name(),
                grouping: identity,
            },
        });
        if counts.roots == total {
            return Ok(counts);
        }
    }
    Err(format!("{namespace} exhausted independent generation").into())
}

pub fn opaque_golden(index: u16) -> String {
    hex(&hash_parts(&[ID_DOMAIN, b"golden\0", &index.to_be_bytes()])[..12])
}

pub fn generate(name: &str, strata: &[(Stratum, usize)], seen: &mut Seen) -> Result<Block> {
    let mut rows = Vec::new();
    let mut counts = BTreeMap::new();
    for &(stratum, total) in strata {
        counts.insert(
            stratum.name(),
            generate_stratum(name, stratum, total, seen, &mut rows)?,
        );
    }
    Stream::for_purpose(DEV_SEED, &format!("{name}/registered-order")).shuffle(&mut rows);
    Ok(Block { rows, counts })
}
