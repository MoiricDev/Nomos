use crate::words;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Clone, Deserialize, Serialize)]
struct Term {
    index: usize,
    role: Option<String>,
    other: Option<usize>,
    definite: bool,
}

#[derive(Deserialize)]
struct Lexicon {
    verbs: BTreeMap<String, (String, String)>,
    nouns: Vec<String>,
    names: Vec<String>,
    templates: BTreeMap<String, Vec<Term>>,
}

fn lexicon() -> Option<Lexicon> {
    serde_json::from_reader(std::fs::File::open("/input/cogs-model.json").ok()?).ok()
}

fn argument(tokens: &[&str], index: usize, lex: &Lexicon) -> Option<String> {
    let word = tokens.get(index)?;
    if lex.names.iter().any(|name| name == word) {
        return Some((*word).to_owned());
    }
    Some(format!("x _ {index}"))
}

fn atom(term: &Term, tokens: &[&str], lex: &Lexicon) -> Option<String> {
    let word = tokens.get(term.index)?.to_ascii_lowercase();
    match (&term.role, term.other) {
        (Some(role), Some(other)) => {
            let prefix = if role.starts_with("nmod . ") {
                if !lex.nouns.contains(&word) {
                    return None;
                }
                &word
            } else {
                &lex.verbs.get(&word)?.0
            };
            Some(format!(
                "{prefix} . {role} ( x _ {} , {} )",
                term.index,
                argument(tokens, other, lex)?
            ))
        }
        (None, None) if lex.nouns.contains(&word) => Some(format!("{word} ( x _ {} )", term.index)),
        _ => None,
    }
}

fn execute(terms: &[Term], tokens: &[&str], lex: &Lexicon) -> Option<String> {
    let mut definites = Vec::new();
    let mut clauses = Vec::new();
    for term in terms {
        let value = atom(term, tokens, lex)?;
        if term.definite {
            definites.push(format!("* {value}"));
        } else {
            clauses.push(value);
        }
    }
    if clauses.is_empty() {
        return None;
    }
    let predicate = clauses.join(" AND ");
    Some(if definites.is_empty() {
        predicate
    } else {
        format!("{} ; {predicate}", definites.join(" ; "))
    })
}

struct Parser<'a> {
    tokens: &'a [&'a str],
    lex: &'a Lexicon,
    cursor: usize,
    terms: Vec<Term>,
}

impl Parser<'_> {
    fn peek(&self) -> Option<String> {
        Some(self.tokens.get(self.cursor)?.to_ascii_lowercase())
    }

    fn eat(&mut self, word: &str) -> bool {
        if self.peek().as_deref() != Some(word) {
            return false;
        }
        self.cursor += 1;
        true
    }

    fn relation(&mut self, at: usize, role: impl Into<String>, argument: usize) {
        self.terms.push(Term {
            index: at,
            role: Some(role.into()),
            other: Some(argument),
            definite: false,
        });
    }

    fn noun_phrase(&mut self, depth: usize) -> Option<usize> {
        if depth >= 20 {
            return None;
        }
        let initial = self.peek()?;
        let item = if matches!(initial.as_str(), "the" | "a" | "an") {
            self.cursor += 1;
            let noun = self.peek()?;
            if !self.lex.nouns.contains(&noun) {
                return None;
            }
            let at = self.cursor;
            self.cursor += 1;
            self.terms.push(Term {
                index: at,
                role: None,
                other: None,
                definite: initial == "the",
            });
            at
        } else if self
            .lex
            .names
            .iter()
            .any(|name| name == self.tokens[self.cursor])
        {
            self.cursor += 1;
            self.cursor - 1
        } else {
            return None;
        };
        if let Some(preposition) = self
            .peek()
            .filter(|word| matches!(word.as_str(), "in" | "on" | "beside"))
        {
            self.cursor += 1;
            let modify = self.noun_phrase(depth + 1)?;
            self.relation(item, format!("nmod . {preposition}"), modify);
        }
        Some(item)
    }

    fn verb_phrase(&mut self, subject: usize, depth: usize) -> Option<usize> {
        if depth >= 20 {
            return None;
        }
        let passive = self.eat("was") || self.eat("were");
        let verb = self.cursor;
        let (_, intransitive_role) = self.lex.verbs.get(&self.peek()?)?;
        self.cursor += 1;
        if self.eat("that") {
            self.relation(verb, "agent", subject);
            let subordinate = self.noun_phrase(depth + 1)?;
            let embedded = self.verb_phrase(subordinate, depth + 1)?;
            self.relation(verb, "ccomp", embedded);
            return Some(verb);
        }
        if !passive && self.eat("to") {
            self.relation(verb, "agent", subject);
            let embedded = self.verb_phrase(subject, depth + 1)?;
            self.relation(verb, "xcomp", embedded);
            return Some(verb);
        }
        let first = self.noun_phrase(depth + 1);
        if passive {
            if let Some(theme) = first {
                self.relation(verb, "recipient", subject);
                self.relation(verb, "theme", theme);
            } else {
                self.relation(verb, "theme", subject);
                if self.eat("to") {
                    let recipient = self.noun_phrase(depth + 1)?;
                    self.relation(verb, "recipient", recipient);
                }
            }
            if self.eat("by") {
                let agent = self.noun_phrase(depth + 1)?;
                self.relation(verb, "agent", agent);
            }
            return Some(verb);
        }
        if let Some(object) = first {
            self.relation(verb, "agent", subject);
            if self.eat("to") {
                if self
                    .peek()
                    .is_some_and(|word| self.lex.verbs.contains_key(&word))
                {
                    self.relation(verb, "theme", object);
                    let embedded = self.verb_phrase(object, depth + 1)?;
                    self.relation(verb, "xcomp", embedded);
                } else {
                    self.relation(verb, "theme", object);
                    let recipient = self.noun_phrase(depth + 1)?;
                    self.relation(verb, "recipient", recipient);
                }
            } else if let Some(theme) = self.noun_phrase(depth + 1) {
                self.relation(verb, "recipient", object);
                self.relation(verb, "theme", theme);
            } else {
                self.relation(verb, "theme", object);
            }
        } else {
            self.relation(verb, intransitive_role.to_owned(), subject);
        }
        Some(verb)
    }
}

fn induce(tokens: &[&str], lex: &Lexicon) -> Option<Vec<Term>> {
    let mut parser = Parser {
        tokens,
        lex,
        cursor: 0,
        terms: Vec::new(),
    };
    let subject = parser.noun_phrase(0)?;
    parser.verb_phrase(subject, 0)?;
    parser.eat(".");
    if parser.cursor != tokens.len() {
        return None;
    }
    parser
        .terms
        .sort_by_key(|term| (!term.definite, term.index, term.role.is_some()));
    Some(parser.terms)
}

fn normalized(tokens: &[&str], lex: &Lexicon) -> Vec<String> {
    tokens
        .iter()
        .enumerate()
        .map(|(index, token)| {
            let lower = token.to_ascii_lowercase();
            if lex.names.iter().any(|name| name == token) {
                return "NAME".to_owned();
            }
            if index
                .checked_sub(1)
                .and_then(|previous| tokens.get(previous))
                .is_some_and(|word| {
                    matches!(word.to_ascii_lowercase().as_str(), "a" | "an" | "the")
                })
                && lex.nouns.contains(&lower)
            {
                return "N".to_owned();
            }
            if lex.verbs.contains_key(&lower) {
                return "V".to_owned();
            }
            lower
        })
        .collect()
}

fn direct(tokens: &[&str], lex: &Lexicon, general: bool) -> Option<String> {
    let signature = normalized(tokens, lex);
    if let Some(template) = lex.templates.get(&signature.join(" ")) {
        return execute(template, tokens, lex);
    }
    if !general {
        return None;
    }
    lex.templates
        .iter()
        .filter_map(|(key, terms)| {
            let pattern: Vec<_> = key.split_ascii_whitespace().collect();
            if pattern.len() != signature.len() {
                return None;
            }
            let distance = pattern
                .iter()
                .zip(&signature)
                .filter(|(a, b)| *a != b)
                .count();
            if distance > 2 {
                return None;
            }
            Some((distance, execute(terms, tokens, lex)?))
        })
        .min_by_key(|(distance, _)| *distance)
        .map(|(_, result)| result)
}

pub fn solve(evidence: &Value, on: bool, general: bool) -> Option<(Value, Value)> {
    let tokens = words(evidence)?;
    let lex = lexicon()?;
    if tokens.len() > 120 {
        return None;
    }
    if !on {
        return Some((Value::Null, json!(direct(&tokens, &lex, general)?)));
    }
    let program = induce(&tokens, &lex)?;
    Some((json!(program), json!(execute(&program, &tokens, &lex))))
}
