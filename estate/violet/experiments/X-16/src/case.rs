use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub type StudyResult<T> = Result<T, String>;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub id: String,
    pub case: Case,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Case {
    ast: Expression,
    choices: Vec<[String; 2]>,
    public_examples: [Example; 4],
    template: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Example {
    x: i32,
    y: i32,
    value: i32,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields, tag = "node", rename_all = "snake_case")]
enum Expression {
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
struct Comparison {
    op: Operator,
    left: Box<Expression>,
    right: Box<Expression>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields, untagged)]
enum Operator {
    Fixed { fixed: String },
    Slot { slot: usize },
}

#[derive(Clone, Copy)]
enum SlotKind {
    Value,
    Arithmetic,
    Comparison,
}

impl SlotKind {
    fn name(self) -> &'static str {
        match self {
            Self::Value => "value",
            Self::Arithmetic => "arithmetic",
            Self::Comparison => "comparison",
        }
    }

    fn accepts(self, token: &str) -> bool {
        match self {
            Self::Value => {
                matches!(token, "x" | "y")
                    || token
                        .parse::<i32>()
                        .is_ok_and(|value| value.to_string() == token)
            }
            Self::Arithmetic => matches!(token, "+" | "-" | "*" | "min" | "max"),
            Self::Comparison => matches!(token, "<" | "<=" | "==" | "!=" | ">=" | ">"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Slot {
    pub kind: &'static str,
    pub path: Vec<u8>,
    pub parent: String,
    pub alternatives: [String; 2],
}

impl Slot {
    pub fn order(&self) -> [usize; 2] {
        if self.alternatives[0] <= self.alternatives[1] {
            [0, 1]
        } else {
            [1, 0]
        }
    }

    pub fn canonical_choices(&self) -> [&str; 2] {
        self.order().map(|index| self.alternatives[index].as_str())
    }

    pub fn spin(&self, bit: usize) -> i8 {
        if bit == self.order()[0] { -1 } else { 1 }
    }
}

pub fn bit(mask: usize, width: usize, slot: usize) -> usize {
    (mask >> (width - 1 - slot)) & 1
}

pub fn bits(mask: usize, width: usize) -> String {
    format!("{mask:0width$b}")
}

pub fn parse_bits(bits: &str, width: usize) -> StudyResult<usize> {
    if bits.len() != width || !bits.bytes().all(|byte| matches!(byte, b'0' | b'1')) {
        return Err(format!("invalid {width}-slot assignment {bits:?}"));
    }
    usize::from_str_radix(bits, 2).map_err(|error| error.to_string())
}

impl Case {
    pub fn slots(&self) -> StudyResult<Vec<Slot>> {
        if !(3..=6).contains(&self.choices.len()) {
            return Err("case must have 3 through 6 slots".into());
        }
        let mut examples = std::collections::BTreeSet::new();
        for example in &self.public_examples {
            if !(-4..=4).contains(&example.x)
                || !(-4..=4).contains(&example.y)
                || !examples.insert((example.x, example.y))
            {
                return Err("four distinct public input pairs on [-4, 4] are required".into());
            }
        }
        let mut found = vec![None; self.choices.len()];
        self.ast.inspect(self, &[], "root", &mut found)?;
        let found = found
            .into_iter()
            .enumerate()
            .map(|(index, slot)| slot.ok_or_else(|| format!("missing slot {index}")))
            .collect::<StudyResult<Vec<_>>>()?;
        if self.template != self.ast.template() {
            return Err("public template differs from its typed AST".into());
        }
        Ok(found)
    }

    pub fn digest(&self) -> StudyResult<[u8; 32]> {
        let value = serde_json::to_value(self).map_err(|error| error.to_string())?;
        let bytes = serde_json::to_vec(&value).map_err(|error| error.to_string())?;
        Ok(Sha256::digest(bytes).into())
    }

    pub fn mismatches(&self, mask: usize) -> StudyResult<u8> {
        let mut mismatches = 0;
        for example in &self.public_examples {
            let actual = self.ast.eval(self, mask, example.x, example.y)?;
            mismatches += u8::from(actual != example.value);
        }
        Ok(mismatches)
    }

    fn slot(
        &self,
        index: usize,
        kind: SlotKind,
        path: &[u8],
        parent: &str,
        found: &mut [Option<Slot>],
    ) -> StudyResult<()> {
        let alternatives = self
            .choices
            .get(index)
            .ok_or_else(|| format!("unknown slot {index}"))?;
        if found[index].is_some()
            || !alternatives.iter().all(|token| {
                kind.accepts(token)
                    && (!matches!(kind, SlotKind::Arithmetic)
                        || matches!(token.as_str(), "+" | "-" | "*"))
            })
        {
            return Err(format!(
                "duplicate slot or ill-typed alternatives at slot {index}"
            ));
        }
        found[index] = Some(Slot {
            kind: kind.name(),
            path: path.to_vec(),
            parent: parent.to_string(),
            alternatives: alternatives.clone(),
        });
        Ok(())
    }

    fn token(&self, index: usize, mask: usize) -> &str {
        &self.choices[index][bit(mask, self.choices.len(), index)]
    }
}

impl Operator {
    fn inspect(
        &self,
        case: &Case,
        kind: SlotKind,
        path: &[u8],
        parent: &str,
        found: &mut [Option<Slot>],
    ) -> StudyResult<String> {
        match self {
            Self::Slot { slot } => {
                case.slot(*slot, kind, path, parent, found)?;
                let [first, second] = found[*slot].as_ref().unwrap().canonical_choices();
                Ok(format!("[{first},{second}]"))
            }
            Self::Fixed { fixed } if kind.accepts(fixed) => Ok(fixed.clone()),
            Self::Fixed { fixed } => {
                Err(format!("invalid fixed {} operator {fixed:?}", kind.name()))
            }
        }
    }

    fn token<'a>(&'a self, case: &'a Case, mask: usize) -> &'a str {
        match self {
            Self::Fixed { fixed } => fixed,
            Self::Slot { slot } => case.token(*slot, mask),
        }
    }

    fn template(&self) -> String {
        match self {
            Self::Fixed { fixed } => fixed.clone(),
            Self::Slot { slot } => format!("{{{slot}}}"),
        }
    }
}

impl Expression {
    fn inspect(
        &self,
        case: &Case,
        path: &[u8],
        parent: &str,
        found: &mut [Option<Slot>],
    ) -> StudyResult<()> {
        if path.len() > 12 {
            return Err("expression exceeds depth limit".into());
        }
        match self {
            Self::X | Self::Y | Self::Literal { .. } => Ok(()),
            Self::ValueSlot { slot } => case.slot(*slot, SlotKind::Value, path, parent, found),
            Self::Binary { op, left, right } => {
                let label = op.inspect(case, SlotKind::Arithmetic, path, parent, found)?;
                left.inspect(case, &[path, &[0]].concat(), &label, found)?;
                right.inspect(case, &[path, &[1]].concat(), &label, found)
            }
            Self::Branch {
                test,
                then,
                otherwise,
            } => {
                let label = test.op.inspect(
                    case,
                    SlotKind::Comparison,
                    &[path, &[0]].concat(),
                    "if",
                    found,
                )?;
                test.left
                    .inspect(case, &[path, &[0, 0]].concat(), &label, found)?;
                test.right
                    .inspect(case, &[path, &[0, 1]].concat(), &label, found)?;
                then.inspect(case, &[path, &[1]].concat(), "if", found)?;
                otherwise.inspect(case, &[path, &[2]].concat(), "if", found)
            }
        }
    }

    fn eval(&self, case: &Case, mask: usize, x: i32, y: i32) -> StudyResult<i32> {
        match self {
            Self::X => Ok(x),
            Self::Y => Ok(y),
            Self::Literal { value } => Ok(*value),
            Self::ValueSlot { slot } => match case.token(*slot, mask) {
                "x" => Ok(x),
                "y" => Ok(y),
                token => token.parse().map_err(|_| "invalid value slot".into()),
            },
            Self::Binary { op, left, right } => {
                let left = left.eval(case, mask, x, y)?;
                let right = right.eval(case, mask, x, y)?;
                match op.token(case, mask) {
                    "+" => left.checked_add(right),
                    "-" => left.checked_sub(right),
                    "*" => left.checked_mul(right),
                    "min" => Some(left.min(right)),
                    "max" => Some(left.max(right)),
                    _ => None,
                }
                .ok_or_else(|| "invalid operation or i32 overflow".into())
            }
            Self::Branch {
                test,
                then,
                otherwise,
            } => {
                let left = test.left.eval(case, mask, x, y)?;
                let right = test.right.eval(case, mask, x, y)?;
                let condition = match test.op.token(case, mask) {
                    "<" => left < right,
                    "<=" => left <= right,
                    "==" => left == right,
                    "!=" => left != right,
                    ">=" => left >= right,
                    ">" => left > right,
                    _ => return Err("invalid comparison operator".into()),
                };
                let selected = if condition { then } else { otherwise };
                selected.eval(case, mask, x, y)
            }
        }
    }

    fn template(&self) -> String {
        match self {
            Self::X => "x".into(),
            Self::Y => "y".into(),
            Self::Literal { value } => value.to_string(),
            Self::ValueSlot { slot } => format!("{{{slot}}}"),
            Self::Binary { op, left, right } => {
                let left = left.template();
                let right = right.template();
                let operator = op.template();
                match op {
                    Operator::Fixed { .. } if matches!(operator.as_str(), "min" | "max") => {
                        format!("i32::{operator}({left}, {right})")
                    }
                    _ => format!("({left} {operator} {right})"),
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
}
