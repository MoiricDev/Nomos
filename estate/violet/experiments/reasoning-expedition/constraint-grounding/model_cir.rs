//! Evaluate one replacement rule for extended grapheme boundaries on Unicode 18 property tuples.

use std::env;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, BufWriter, Write};
use std::path::Path;
use std::process::ExitCode;

const RULES: [&str; 13] = [
    "3", "4", "5", "6", "7", "8", "9", "9a", "9b", "9c", "11", "12", "13",
];
const MAX_RULE_BYTES: u64 = 4096;
const MAX_NESTING: usize = 32;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Property {
    Cr,
    Lf,
    Control,
    L,
    V,
    T,
    Lv,
    Lvt,
    Extend,
    Zwj,
    SpacingMark,
    Prepend,
    Ri,
    Other,
    Linker,
    InExtend,
    Consonant,
    Ep,
}

impl Property {
    fn parse(text: &str) -> Option<Self> {
        use Property::*;
        Some(match text {
            "CR" => Cr,
            "LF" => Lf,
            "Control" => Control,
            "L" => L,
            "V" => V,
            "T" => T,
            "LV" => Lv,
            "LVT" => Lvt,
            "Extend" => Extend,
            "ZWJ" => Zwj,
            "SpacingMark" => SpacingMark,
            "Prepend" => Prepend,
            "RI" => Ri,
            "Other" => Other,
            "Linker" => Linker,
            "InExtend" => InExtend,
            "Consonant" => Consonant,
            "EP" => Ep,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy)]
struct Signature {
    gcb: Property,
    incb: Option<Property>,
    ep: bool,
}

impl Signature {
    fn parse(text: &str) -> Option<Self> {
        use Property::*;
        let (gcb, rest) = text.split_once('/')?;
        let (incb, ep) = rest.split_once('/')?;
        let gcb = Property::parse(gcb)?;
        if matches!(gcb, Linker | InExtend | Consonant | Ep) {
            return None;
        }
        let incb = match incb {
            "None" => None,
            "Linker" => Some(Linker),
            "InExtend" => Some(InExtend),
            "Consonant" => Some(Consonant),
            _ => return None,
        };
        let ep = match ep {
            "0" => false,
            "1" => true,
            _ => return None,
        };
        Some(Self { gcb, incb, ep })
    }

    fn has(self, property: Property) -> bool {
        self.gcb == property || self.incb == Some(property) || (property == Property::Ep && self.ep)
    }
}

#[derive(Clone, Copy)]
enum Atom {
    Any,
    Has(Property),
    Lacks(Property),
}

impl Atom {
    fn matches(self, signature: Signature) -> bool {
        match self {
            Self::Any => true,
            Self::Has(property) => signature.has(property),
            Self::Lacks(property) => !signature.has(property),
        }
    }
}

enum Expr {
    Empty,
    Start,
    End,
    Atom(Atom),
    Sequence(Vec<Self>),
    Alternate(Vec<Self>),
    Repeat(Box<Self>, bool),
}

#[derive(Clone, Copy)]
struct Token<'a> {
    text: &'a str,
    separated: bool,
}

fn tokenize(text: &str) -> io::Result<Vec<Token<'_>>> {
    if !text.is_ascii() {
        return Err(invalid("pattern syntax must be ASCII"));
    }
    let bytes = text.as_bytes();
    let punctuation = |byte| b".()|*+~^$@".contains(&byte);
    let mut tokens = Vec::new();
    let mut end = 0;
    while end < bytes.len() {
        let before_space = end;
        while end < bytes.len() && bytes[end].is_ascii_whitespace() {
            end += 1;
        }
        if end == bytes.len() {
            break;
        }
        let start = end;
        end += 1;
        if !punctuation(bytes[start]) {
            while end < bytes.len() && !bytes[end].is_ascii_whitespace() && !punctuation(bytes[end])
            {
                end += 1;
            }
        }
        tokens.push(Token {
            text: &text[start..end],
            separated: start != before_space,
        });
    }
    Ok(tokens)
}

struct Parser<'a> {
    tokens: std::iter::Peekable<std::vec::IntoIter<Token<'a>>>,
}

impl Parser<'_> {
    fn alternate(&mut self, depth: usize) -> io::Result<Expr> {
        let first = self.sequence(depth)?;
        if !self.consume("|") {
            return Ok(first);
        }
        let mut alternatives = vec![first, self.sequence(depth)?];
        while self.consume("|") {
            alternatives.push(self.sequence(depth)?);
        }
        Ok(Expr::Alternate(alternatives))
    }

    fn sequence(&mut self, depth: usize) -> io::Result<Expr> {
        let mut terms = Vec::new();
        while let Some(token) = self.tokens.peek() {
            if matches!(token.text, "|" | ")") {
                break;
            }
            if !terms.is_empty() && !token.separated {
                return Err(invalid(
                    "concatenated expressions must be separated by whitespace",
                ));
            }
            terms.push(self.term(depth)?);
        }
        match terms.len() {
            0 => Err(invalid("empty pattern or alternative, use @")),
            1 => Ok(terms.pop().expect("one term")),
            _ => Ok(Expr::Sequence(terms)),
        }
    }

    fn consume(&mut self, expected: &str) -> bool {
        self.tokens
            .next_if(|token| token.text == expected)
            .is_some()
    }

    fn term(&mut self, depth: usize) -> io::Result<Expr> {
        let token = self
            .tokens
            .next()
            .ok_or_else(|| invalid("expected a pattern term"))?
            .text;
        let term = match token {
            "(" => {
                if depth == MAX_NESTING {
                    return Err(invalid("pattern is nested too deeply"));
                }
                let group = self.alternate(depth + 1)?;
                if !self.consume(")") {
                    return Err(invalid("missing closing parenthesis"));
                }
                group
            }
            "." => Expr::Atom(Atom::Any),
            "^" => Expr::Start,
            "$" => Expr::End,
            "@" => Expr::Empty,
            "~" => {
                let property = self
                    .tokens
                    .next()
                    .and_then(|token| Property::parse(token.text))
                    .ok_or_else(|| invalid("~ must negate a property"))?;
                Expr::Atom(Atom::Lacks(property))
            }
            _ => {
                Expr::Atom(Atom::Has(Property::parse(token).ok_or_else(|| {
                    invalid(format!("unknown pattern token {token:?}"))
                })?))
            }
        };
        if self.consume("*") {
            Ok(Expr::Repeat(Box::new(term), false))
        } else if self.consume("+") {
            Ok(Expr::Repeat(Box::new(term), true))
        } else {
            Ok(term)
        }
    }
}

#[derive(Clone, Copy)]
enum State {
    Accept,
    Start(usize),
    End(usize),
    Consume(Atom, usize),
    Split(usize, usize),
}

struct Pattern {
    states: Vec<State>,
    start: usize,
    reverse: bool,
}

impl Pattern {
    fn parse(text: &str, reverse: bool) -> io::Result<Self> {
        let mut parser = Parser {
            tokens: tokenize(text)?.into_iter().peekable(),
        };
        let expr = parser.alternate(0)?;
        if parser.tokens.peek().is_some() {
            return Err(invalid("unexpected token after pattern"));
        }
        let mut pattern = Self {
            states: vec![State::Accept],
            start: 0,
            reverse,
        };
        pattern.start = pattern.compile(&expr, 0);
        Ok(pattern)
    }

    fn push(&mut self, state: State) -> usize {
        let index = self.states.len();
        self.states.push(state);
        index
    }

    fn compile(&mut self, expr: &Expr, next: usize) -> usize {
        match expr {
            Expr::Empty => next,
            Expr::Start => self.push(State::Start(next)),
            Expr::End => self.push(State::End(next)),
            Expr::Atom(atom) => self.push(State::Consume(*atom, next)),
            Expr::Sequence(terms) => {
                let mut start = next;
                if self.reverse {
                    for term in terms {
                        start = self.compile(term, start);
                    }
                } else {
                    for term in terms.iter().rev() {
                        start = self.compile(term, start);
                    }
                }
                start
            }
            Expr::Alternate(terms) => {
                let mut terms = terms.iter();
                let mut start = self.compile(terms.next().expect("an alternate branch"), next);
                for term in terms {
                    let branch = self.compile(term, next);
                    start = self.push(State::Split(start, branch));
                }
                start
            }
            Expr::Repeat(term, one_or_more) => {
                let head = self.push(State::Accept);
                let body = self.compile(term, head);
                self.states[head] = State::Split(body, next);
                if *one_or_more { body } else { head }
            }
        }
    }

    fn matches(&self, symbols: &[Signature], mut offset: usize) -> bool {
        let mut seen = vec![usize::MAX; self.states.len()];
        let mut pending = vec![self.start];
        let mut next = Vec::new();
        let mut step = 0;
        while !pending.is_empty() {
            let adjacent = if self.reverse {
                offset.checked_sub(1).and_then(|index| symbols.get(index))
            } else {
                symbols.get(offset)
            };
            while let Some(state) = pending.pop() {
                if seen[state] == step {
                    continue;
                }
                seen[state] = step;
                match self.states[state] {
                    State::Accept => return true,
                    State::Start(follow) if offset == 0 => pending.push(follow),
                    State::End(follow) if offset == symbols.len() => pending.push(follow),
                    State::Split(first, second) => pending.extend([first, second]),
                    State::Consume(atom, follow)
                        if adjacent.is_some_and(|symbol| atom.matches(*symbol)) =>
                    {
                        next.push(follow);
                    }
                    _ => {}
                }
            }
            if next.is_empty() {
                break;
            }
            offset = if self.reverse { offset - 1 } else { offset + 1 };
            step += 1;
            std::mem::swap(&mut pending, &mut next);
        }
        false
    }
}

struct Proposal {
    rule: &'static str,
    breaks: bool,
    left: Pattern,
    right: Pattern,
}

impl Proposal {
    fn load(rule: &'static str, path: &Path) -> io::Result<Self> {
        use std::io::Read;
        let mut input = String::new();
        File::open(path)?
            .take(MAX_RULE_BYTES + 1)
            .read_to_string(&mut input)?;
        if input.len() as u64 > MAX_RULE_BYTES {
            return Err(invalid("rule exceeds 4096 bytes"));
        }
        let parts: Vec<_> = input.split(';').map(str::trim).collect();
        let [action, left, right] = parts.as_slice() else {
            return Err(invalid("expected ACTION ; LEFT ; RIGHT"));
        };
        let breaks = match *action {
            "BREAK" => true,
            "JOIN" => false,
            _ => return Err(invalid("action must be BREAK or JOIN")),
        };
        Ok(Self {
            rule,
            breaks,
            left: Pattern::parse(left, true)?,
            right: Pattern::parse(right, false)?,
        })
    }

    fn evaluate(&self, symbols: &[Signature], offset: usize) -> Option<bool> {
        (self.left.matches(symbols, offset) && self.right.matches(symbols, offset))
            .then_some(self.breaks)
    }
}

fn normative(rule: &str, left: &[Signature], right: Signature) -> Option<bool> {
    use Property::*;
    let prior = left[left.len() - 1];
    let pair = (prior.gcb, right.gcb);
    match rule {
        "3" if pair == (Cr, Lf) => Some(false),
        "4" if matches!(prior.gcb, Control | Cr | Lf) => Some(true),
        "5" if matches!(right.gcb, Control | Cr | Lf) => Some(true),
        "6" if matches!(pair, (L, L | V | Lv | Lvt)) => Some(false),
        "7" if matches!(pair, (Lv | V, V | T)) => Some(false),
        "8" if matches!(pair, (Lvt | T, T)) => Some(false),
        "9" if matches!(right.gcb, Extend | Zwj) => Some(false),
        "9a" if right.gcb == SpacingMark => Some(false),
        "9b" if prior.gcb == Prepend => Some(false),
        "9c" if right.incb == Some(Consonant)
            && left
                .iter()
                .rev()
                .find(|prop| prop.incb != Some(InExtend))
                .is_some_and(|prop| prop.incb == Some(Linker)) =>
        {
            Some(false)
        }
        "11" if prior.gcb == Zwj
            && right.ep
            && left[..left.len() - 1]
                .iter()
                .rev()
                .find(|prop| prop.ep || prop.gcb != Extend)
                .is_some_and(|prop| prop.ep) =>
        {
            Some(false)
        }
        "12" | "13" if pair == (Ri, Ri) => {
            let count = left.iter().rev().take_while(|prop| prop.gcb == Ri).count();
            let reaches_start = count == left.len();
            (count % 2 == 1 && reaches_start == (rule == "12")).then_some(false)
        }
        "999" => Some(true),
        _ => None,
    }
}

fn breaks(symbols: &[Signature], offset: usize, proposal: Option<&Proposal>) -> bool {
    for rule in RULES.into_iter().chain(["999"]) {
        let action = match proposal {
            Some(proposal) if proposal.rule == rule => proposal.evaluate(symbols, offset),
            _ => normative(rule, &symbols[..offset], symbols[offset]),
        };
        if let Some(breaks) = action {
            return breaks;
        }
    }
    true
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

fn parse_point(line: &str) -> io::Result<(usize, Vec<Signature>)> {
    let mut fields = line.split('\t');
    let (Some(id), Some(offset), Some(signatures), None) =
        (fields.next(), fields.next(), fields.next(), fields.next())
    else {
        return Err(invalid(
            "expected ID, offset and signatures separated by tabs",
        ));
    };
    if id.is_empty() {
        return Err(invalid("point ID is empty"));
    }
    let offset = offset
        .parse::<usize>()
        .ok()
        .filter(|_| offset.bytes().all(|byte| byte.is_ascii_digit()))
        .ok_or_else(|| invalid("expected a decimal offset"))?;
    let symbols = signatures
        .split(' ')
        .map(|value| {
            Signature::parse(value)
                .ok_or_else(|| invalid(format!("invalid character signature {value:?}")))
        })
        .collect::<io::Result<Vec<_>>>()?;
    if offset == 0 || offset >= symbols.len() {
        return Err(invalid("point offset must be interior"));
    }
    Ok((offset, symbols))
}

fn run() -> io::Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let (proposal, points) = match args.as_slice() {
        [mode, points] if mode == "--reference" => (None, points),
        [rule, path, points] => {
            let rule = RULES
                .into_iter()
                .chain(["999"])
                .find(|&value| rule.to_str() == Some(value))
                .ok_or_else(|| invalid("unknown reference rule"))?;
            (Some(Proposal::load(rule, Path::new(path))?), points)
        }
        _ => return Err(invalid("unexpected arguments")),
    };
    let input = BufReader::new(fs::File::open(points)?);
    let mut output = BufWriter::new(io::stdout().lock());
    for (row, line) in input.lines().enumerate() {
        let (offset, symbols) = parse_point(&line?)
            .map_err(|error| invalid(format!("point line {}: {error}", row + 1)))?;
        output.write_all(if breaks(&symbols, offset, proposal.as_ref()) {
            b"1\n"
        } else {
            b"0\n"
        })?;
    }
    output.flush()
}

fn main() -> ExitCode {
    if let Err(error) = run() {
        eprintln!(
            "{error}\nUsage: model_cir REFERENCE_RULE RULE_FILE POINTS_TSV\n       model_cir --reference POINTS_TSV"
        );
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
