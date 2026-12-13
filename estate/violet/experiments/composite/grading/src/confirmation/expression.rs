use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fmt;

pub const DOMAIN_SIZE: usize = 81;
pub const ARITHMETIC: &[&str] = &["+", "-", "*"];
pub const FIXED_ARITHMETIC: &[&str] = &["+", "-", "*", "min", "max"];
pub const COMPARISONS: &[&str] = &["<", "<=", "==", "!=", ">=", ">"];
pub const VALUES: &[&str] = &[
    "x", "x", "x", "y", "y", "y", "-3", "-2", "-1", "0", "0", "1", "2", "3",
];

pub type Choices = Vec<[String; 2]>;
pub type TruthTable = [i32; DOMAIN_SIZE];

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields, tag = "node", rename_all = "snake_case")]
pub enum Expression {
    X,
    Y,
    Literal {
        value: i32,
    },
    ValueSlot {
        slot: usize,
    },
    Binary {
        op: Operator,
        left: Box<Self>,
        right: Box<Self>,
    },
    Branch {
        test: Comparison,
        then: Box<Self>,
        #[serde(rename = "else")]
        otherwise: Box<Self>,
    },
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Comparison {
    pub op: Operator,
    pub left: Box<Expression>,
    pub right: Box<Expression>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields, untagged)]
pub enum Operator {
    Fixed { fixed: String },
    Slot { slot: usize },
}

#[derive(Clone, Copy, Debug)]
pub enum EvalError {
    Overflow,
    Invalid,
}

impl fmt::Display for EvalError {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Overflow => write!(output, "in-domain i32 arithmetic exceeded its bounds"),
            Self::Invalid => write!(output, "invalid expression token or assignment"),
        }
    }
}

impl std::error::Error for EvalError {}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Case {
    pub ast: Expression,
    pub choices: Choices,
    pub public_examples: [Example; 4],
    pub template: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Example {
    pub x: i32,
    pub y: i32,
    pub value: i32,
}

impl Case {
    pub fn new(ast: Expression, choices: Choices, public_examples: [Example; 4]) -> Self {
        Self {
            template: ast.template(),
            ast,
            choices,
            public_examples,
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        if !(3..=6).contains(&self.choices.len()) {
            return Err("case must have 3 through 6 slots".into());
        }
        let mut positions = BTreeSet::new();
        for example in &self.public_examples {
            if !(-4..=4).contains(&example.x)
                || !(-4..=4).contains(&example.y)
                || !positions.insert((example.x, example.y))
            {
                return Err("four distinct public inputs on [-4, 4] are required".into());
            }
        }
        let mut found = vec![false; self.choices.len()];
        self.ast.validate(&self.choices, &mut found, 0)?;
        if found.contains(&false) || self.template != self.ast.template() {
            return Err("public template or slot indices differ from the typed AST".into());
        }
        Ok(())
    }

    pub fn public_mismatches(&self, mask: usize) -> Result<u8, EvalError> {
        let mut failures = 0;
        for example in &self.public_examples {
            let actual = self
                .ast
                .evaluate(&self.choices, mask, example.x, example.y)?;
            failures += u8::from(actual != example.value);
        }
        Ok(failures)
    }
}

pub fn point(index: usize) -> (i32, i32) {
    (index as i32 / 9 - 4, index as i32 % 9 - 4)
}

pub fn bits(mask: usize, width: usize) -> String {
    format!("{mask:0width$b}")
}

fn token(choices: &[[String; 2]], slot: usize, mask: usize) -> Result<&str, EvalError> {
    let alternatives = choices.get(slot).ok_or(EvalError::Invalid)?;
    let bit = mask >> (choices.len() - 1 - slot) & 1;
    Ok(&alternatives[bit])
}

fn value(token: &str, x: i32, y: i32) -> Result<i32, EvalError> {
    match token {
        "x" => Ok(x),
        "y" => Ok(y),
        token => token.parse().map_err(|_| EvalError::Invalid),
    }
}

fn validate_slot(
    slot: usize,
    choices: &[[String; 2]],
    found: &mut [bool],
    accepts: impl Fn(&str) -> bool,
) -> Result<(), String> {
    let pair = choices
        .get(slot)
        .ok_or_else(|| format!("unknown slot {slot}"))?;
    if found[slot] || !pair.iter().all(|token| accepts(token)) {
        return Err(format!(
            "duplicate slot or ill-typed alternatives at slot {slot}"
        ));
    }
    found[slot] = true;
    Ok(())
}

impl Operator {
    pub fn fixed(token: &str) -> Self {
        Self::Fixed {
            fixed: token.into(),
        }
    }

    pub fn slot(slot: usize) -> Self {
        Self::Slot { slot }
    }

    fn selected<'a>(
        &'a self,
        choices: &'a [[String; 2]],
        mask: usize,
    ) -> Result<&'a str, EvalError> {
        match self {
            Self::Fixed { fixed } => Ok(fixed),
            Self::Slot { slot } => token(choices, *slot, mask),
        }
    }

    fn template(&self) -> String {
        match self {
            Self::Fixed { fixed } => fixed.clone(),
            Self::Slot { slot } => format!("{{{slot}}}"),
        }
    }

    fn validate(
        &self,
        choices: &[[String; 2]],
        found: &mut [bool],
        legal_fixed: &[&str],
        legal_slot: &[&str],
    ) -> Result<(), String> {
        match self {
            Self::Slot { slot } => {
                validate_slot(*slot, choices, found, |token| legal_slot.contains(&token))
            }
            Self::Fixed { fixed } if legal_fixed.contains(&fixed.as_str()) => Ok(()),
            Self::Fixed { fixed } => Err(format!("invalid fixed operator {fixed:?}")),
        }
    }

    fn shape(&self, choices: &[[String; 2]]) -> String {
        if let Self::Slot { slot } = self {
            let mut pair = choices[*slot].each_ref().map(String::as_str);
            pair.sort_unstable();
            return format!("hole:{}", pair.join(","));
        }
        match self.selected(choices, 0).expect("fixed operator") {
            "+" | "-" => "sum",
            "*" => "product",
            "min" | "max" => "extremum",
            "<" | "<=" | ">" | ">=" => "order",
            "==" | "!=" => "equality",
            _ => unreachable!("generated operator has a canonical family"),
        }
        .into()
    }
}

impl Expression {
    pub fn atom(token: &str) -> Self {
        match token {
            "x" => Self::X,
            "y" => Self::Y,
            token => Self::Literal {
                value: token.parse().expect("generator literal"),
            },
        }
    }

    pub fn binary(op: Operator, left: Self, right: Self) -> Self {
        Self::Binary {
            op,
            left: Box::new(left),
            right: Box::new(right),
        }
    }

    pub fn branch(op: Operator, left: Self, right: Self, then: Self, otherwise: Self) -> Self {
        Self::Branch {
            test: Comparison {
                op,
                left: Box::new(left),
                right: Box::new(right),
            },
            then: Box::new(then),
            otherwise: Box::new(otherwise),
        }
    }

    pub fn evaluate(
        &self,
        choices: &[[String; 2]],
        mask: usize,
        x: i32,
        y: i32,
    ) -> Result<i32, EvalError> {
        match self {
            Self::X => Ok(x),
            Self::Y => Ok(y),
            Self::Literal { value } => Ok(*value),
            Self::ValueSlot { slot } => value(token(choices, *slot, mask)?, x, y),
            Self::Binary { op, left, right } => {
                let left = left.evaluate(choices, mask, x, y)?;
                let right = right.evaluate(choices, mask, x, y)?;
                match op.selected(choices, mask)? {
                    "+" => left.checked_add(right),
                    "-" => left.checked_sub(right),
                    "*" => left.checked_mul(right),
                    "min" => Some(left.min(right)),
                    "max" => Some(left.max(right)),
                    _ => return Err(EvalError::Invalid),
                }
                .ok_or(EvalError::Overflow)
            }
            Self::Branch {
                test,
                then,
                otherwise,
            } => {
                let left = test.left.evaluate(choices, mask, x, y)?;
                let right = test.right.evaluate(choices, mask, x, y)?;
                let condition = match test.op.selected(choices, mask)? {
                    "<" => left < right,
                    "<=" => left <= right,
                    "==" => left == right,
                    "!=" => left != right,
                    ">=" => left >= right,
                    ">" => left > right,
                    _ => return Err(EvalError::Invalid),
                };
                // All generated assignments must stay bounded in inactive branches too.
                let yes = then.evaluate(choices, mask, x, y)?;
                let no = otherwise.evaluate(choices, mask, x, y)?;
                Ok(if condition { yes } else { no })
            }
        }
    }

    pub fn truth_table(
        &self,
        choices: &[[String; 2]],
        mask: usize,
    ) -> Result<TruthTable, EvalError> {
        let mut expected = [0; DOMAIN_SIZE];
        for (index, result) in expected.iter_mut().enumerate() {
            let (x, y) = point(index);
            *result = self.evaluate(choices, mask, x, y)?;
        }
        Ok(expected)
    }

    pub fn shape(&self, choices: &[[String; 2]]) -> String {
        match self {
            Self::X | Self::Y => "var".into(),
            Self::Literal { .. } => "literal".into(),
            Self::ValueSlot { slot } => {
                let mut pair = choices[*slot].each_ref().map(|token| match token.as_str() {
                    "x" | "y" => "var",
                    _ => "literal",
                });
                pair.sort_unstable();
                format!("hole:{}", pair.join(","))
            }
            Self::Binary { op, left, right } => {
                let mut children = [left.shape(choices), right.shape(choices)];
                children.sort_unstable();
                let [left, right] = children;
                format!("({}|{left}|{right})", op.shape(choices))
            }
            Self::Branch {
                test,
                then,
                otherwise,
            } => {
                let mut inputs = [test.left.shape(choices), test.right.shape(choices)];
                let mut outputs = [then.shape(choices), otherwise.shape(choices)];
                inputs.sort_unstable();
                outputs.sort_unstable();
                let [left, right] = inputs;
                let [yes, no] = outputs;
                format!("(if|{}|{left}|{right}|{yes}|{no})", test.op.shape(choices))
            }
        }
    }

    pub fn template(&self) -> String {
        match self {
            Self::X => "x".into(),
            Self::Y => "y".into(),
            Self::Literal { value } => value.to_string(),
            Self::ValueSlot { slot } => format!("{{{slot}}}"),
            Self::Binary { op, left, right } => {
                let (left, right, op) = (left.template(), right.template(), op.template());
                match op.as_str() {
                    "min" | "max" => format!("i32::{op}({left}, {right})"),
                    _ => format!("({left} {op} {right})"),
                }
            }
            Self::Branch {
                test,
                then,
                otherwise,
            } => format!(
                "(if {} {} {} {{ {} }} else {{ {} }})",
                test.left.template(),
                test.op.template(),
                test.right.template(),
                then.template(),
                otherwise.template(),
            ),
        }
    }

    fn validate(
        &self,
        choices: &[[String; 2]],
        found: &mut [bool],
        depth: usize,
    ) -> Result<(), String> {
        if depth > 12 {
            return Err("expression exceeds depth limit".into());
        }
        match self {
            Self::X | Self::Y | Self::Literal { .. } => Ok(()),
            Self::ValueSlot { slot } => validate_slot(*slot, choices, found, |token| {
                matches!(token, "x" | "y")
                    || token
                        .parse::<i32>()
                        .is_ok_and(|value| value.to_string() == token)
            }),
            Self::Binary { op, left, right } => {
                op.validate(choices, found, FIXED_ARITHMETIC, ARITHMETIC)?;
                left.validate(choices, found, depth + 1)?;
                right.validate(choices, found, depth + 1)
            }
            Self::Branch {
                test,
                then,
                otherwise,
            } => {
                test.op.validate(choices, found, COMPARISONS, COMPARISONS)?;
                test.left.validate(choices, found, depth + 2)?;
                test.right.validate(choices, found, depth + 2)?;
                then.validate(choices, found, depth + 1)?;
                otherwise.validate(choices, found, depth + 1)
            }
        }
    }
}
