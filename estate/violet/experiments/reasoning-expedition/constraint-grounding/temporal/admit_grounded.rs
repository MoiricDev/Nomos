//! Admit only well-formed formulas grounded in the supplied canonical atom catalog.

#[allow(dead_code)]
#[path = "trace_eval.rs"]
mod trace_eval;

use std::collections::BTreeSet;
use std::env;
use std::fs::File;
use std::io::{self, BufRead, BufReader, BufWriter, Read, Write};
use std::process::ExitCode;
use trace_eval::{Mode, evaluate};

const MAX_ROW_BYTES: u64 = 16_384;
const MAX_BODY_BYTES: usize = 8192;
const MAX_ATOM_BYTES: usize = 1024;
const MAX_PROPOSALS: usize = 16_384;
const MAX_ATOMS: usize = 100_000;
const ROLES: [&str; 3] = ["prop_1", "prop_2", "prop_3"];

type Catalog = BTreeSet<String>;

#[derive(Debug, PartialEq, Eq)]
enum Admission {
    Admitted(String, String),
    Status(&'static str),
}

impl Admission {
    fn fields(&self) -> (&str, &str, &str) {
        match self {
            Self::Admitted(formula, bindings) => ("admitted", formula, bindings),
            Self::Status(status) => (status, "-", "-"),
        }
    }
}

fn role_index(role: &str) -> Option<usize> {
    ROLES.iter().position(|&known| known == role)
}

fn tokens(formula: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    for word in formula.split_ascii_whitespace() {
        let mut start = 0;
        for (index, byte) in word.bytes().enumerate() {
            if matches!(byte, b'(' | b')') {
                if start < index {
                    tokens.push(&word[start..index]);
                }
                tokens.push(&word[index..index + 1]);
                start = index + 1;
            }
        }
        if start < word.len() {
            tokens.push(&word[start..]);
        }
    }
    tokens
}

fn atom_character(byte: &u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-')
}

fn replace_declared_atoms(formula: &str, bindings: [Option<&str>; ROLES.len()]) -> String {
    let bytes = formula.as_bytes();
    let mut normalized = String::with_capacity(formula.len());
    let mut copied = 0;
    for (start, _) in formula.char_indices() {
        if start < copied
            || start
                .checked_sub(1)
                .and_then(|i| bytes.get(i))
                .is_some_and(atom_character)
        {
            continue;
        }
        let matched = ROLES
            .into_iter()
            .zip(bindings)
            .filter_map(|(role, atom)| atom.map(|atom| (role, atom)))
            .filter(|(_, atom)| {
                formula[start..].starts_with(*atom)
                    && !bytes.get(start + atom.len()).is_some_and(atom_character)
            })
            .max_by_key(|(_, atom)| atom.len());
        if let Some((role, atom)) = matched {
            normalized.push_str(&formula[copied..start]);
            normalized.push_str(role);
            copied = start + atom.len();
        }
    }
    normalized.push_str(&formula[copied..]);
    normalized
}

fn admit(body: &str, catalog: &Catalog, normalize_atoms: bool) -> Admission {
    if body.len() > MAX_BODY_BYTES {
        return Admission::Status("shape");
    }
    let body = body.trim_ascii();
    if body == "hold" {
        return Admission::Status("hold");
    }
    let Some((formula, spec)) = body.split_once("||") else {
        return Admission::Status("shape");
    };
    if spec.contains("||") || body.contains("|||") {
        return Admission::Status("shape");
    }

    let assignments: Option<Vec<_>> = spec
        .split(';')
        .map(|field| {
            let (role, atom) = field.split_once('=')?;
            let role = role.trim_ascii();
            let atom = atom.trim_ascii();
            (!role.is_empty() && !atom.is_empty() && !atom.contains('=')).then_some((role, atom))
        })
        .collect();
    let Some(assignments) = assignments else {
        return Admission::Status("shape");
    };
    let mut bindings = [None; ROLES.len()];
    let mut bound = 0u8;
    for (role, atom) in assignments {
        let Some(index) = role_index(role) else {
            return Admission::Status("binding");
        };
        if bindings[index].is_some() || bindings.contains(&Some(atom)) || !catalog.contains(atom) {
            return Admission::Status("binding");
        }
        bindings[index] = Some(atom);
        bound |= 1 << index;
    }

    let normalized_atoms;
    let formula = if normalize_atoms {
        normalized_atoms = replace_declared_atoms(formula, bindings);
        &normalized_atoms
    } else {
        formula
    };
    let tokens = tokens(formula);
    let mut used = 0u8;
    for &token in &tokens {
        if let Some(index) = role_index(token) {
            used |= 1 << index;
        } else if !matches!(
            token,
            "(" | ")"
                | "not"
                | "next"
                | "finally"
                | "globally"
                | "until"
                | "and"
                | "or"
                | "implies"
                | "double_implies"
        ) {
            return Admission::Status("formula");
        }
    }
    if used != bound {
        return Admission::Status("formula");
    }
    let normalized = tokens.join(" ");
    if evaluate(&normalized, &[0], Mode::Equivalence).is_err() {
        return Admission::Status("formula");
    }
    let canonical_spec = ROLES
        .into_iter()
        .zip(bindings)
        .filter_map(|(role, atom)| atom.map(|atom| format!("{role}={atom}")))
        .collect::<Vec<_>>()
        .join(";");
    Admission::Admitted(normalized, canonical_spec)
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

fn rows(
    mut input: impl BufRead,
    max_rows: usize,
    mut consume: impl FnMut(&str) -> io::Result<()>,
) -> io::Result<()> {
    let mut buffer = String::new();
    let mut row = 0;
    loop {
        buffer.clear();
        let bytes = (&mut input)
            .take(MAX_ROW_BYTES + 1)
            .read_line(&mut buffer)?;
        if bytes == 0 {
            return Ok(());
        }
        row += 1;
        if row > max_rows || bytes as u64 > MAX_ROW_BYTES || !buffer.is_ascii() {
            return Err(invalid(format!(
                "row {row} exceeds the input bounds or is non-ASCII"
            )));
        }
        let record = if let Some(record) = buffer.strip_suffix('\n') {
            record.strip_suffix('\r').unwrap_or(record)
        } else {
            &buffer
        };
        consume(record).map_err(|error| invalid(format!("row {row}: {error}")))?;
    }
}

fn load_catalog(input: impl BufRead) -> io::Result<Catalog> {
    let mut catalog = Catalog::new();
    rows(input, MAX_ATOMS, |atom| {
        if atom.is_empty()
            || atom.len() > MAX_ATOM_BYTES
            || !atom
                .bytes()
                .all(|byte| byte.is_ascii_graphic() && !b";=|".contains(&byte))
        {
            return Err(invalid("expected one exact canonical atom"));
        }
        if !catalog.insert(atom.to_owned()) {
            return Err(invalid("duplicate canonical atom"));
        }
        Ok(())
    })?;
    if catalog.is_empty() {
        return Err(invalid("empty canonical atom catalog"));
    }
    Ok(catalog)
}

fn read_proposals(
    input: impl BufRead,
    catalog: &Catalog,
    normalize_atoms: bool,
) -> io::Result<Vec<(String, Admission)>> {
    let mut seen = BTreeSet::new();
    let mut results = Vec::new();
    rows(input, MAX_PROPOSALS, |row| {
        let (id, body) = row
            .split_once('\t')
            .ok_or_else(|| invalid("expected ID and body"))?;
        if body.contains('\t') {
            return Err(invalid("expected exactly two columns"));
        }
        if id.len() != 24
            || !id
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        {
            return Err(invalid("ID must be 24 lowercase hexadecimal digits"));
        }
        if !seen.insert(id.to_owned()) {
            return Err(invalid(format!("duplicate ID {id}")));
        }
        results.push((id.to_owned(), admit(body, catalog, normalize_atoms)));
        Ok(())
    })?;
    Ok(results)
}

fn run() -> io::Result<()> {
    let mut args = env::args_os().skip(1);
    let path = args
        .next()
        .ok_or_else(|| invalid("missing canonical atom catalog"))?;
    let normalize_atoms = match args.next() {
        None => false,
        Some(flag) if flag == "--normalize-atoms" && args.next().is_none() => true,
        Some(_) => return Err(invalid("unexpected CLI argument")),
    };
    let catalog = load_catalog(BufReader::new(File::open(path)?))?;
    let results = read_proposals(io::stdin().lock(), &catalog, normalize_atoms)?;
    let mut output = BufWriter::new(io::stdout().lock());
    for (id, result) in results {
        let (status, formula, bindings) = result.fields();
        writeln!(output, "{id}\t{status}\t{formula}\t{bindings}")?;
    }
    output.flush()
}

fn main() -> ExitCode {
    if let Err(error) = run() {
        eprintln!(
            "{error}\nUsage: admit_grounded canonical-atoms.tsv [--normalize-atoms] < proposals.tsv"
        );
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strict(body: &str, catalog: &Catalog) -> Admission {
        admit(body, catalog, false)
    }

    fn catalog() -> Catalog {
        load_catalog(&b"idle\npickup(box)\ndeliver(box,dock)\n"[..]).unwrap()
    }

    #[test]
    fn hold_and_shape() {
        let catalog = catalog();
        assert_eq!(strict("  hold   ", &catalog).fields(), ("hold", "-", "-"));
        for body in [
            "HOLD",
            "",
            "prop_1 || prop_1=idle;",
            "prop_1 ||| prop_1=idle",
            "prop_1 || prop_4=idle;broken",
        ] {
            assert_eq!(strict(body, &catalog).fields(), ("shape", "-", "-"));
        }
    }

    #[test]
    fn role_order_and_scope() {
        let catalog = catalog();
        let result = strict(
            "(prop_3) until next(prop_1) || prop_3=idle; prop_1 = pickup(box)",
            &catalog,
        );
        assert_eq!(
            result.fields(),
            (
                "admitted",
                "( prop_3 ) until next ( prop_1 )",
                "prop_1=pickup(box);prop_3=idle"
            )
        );
        assert_eq!(
            strict("prop_3 || prop_3=idle", &catalog).fields().0,
            "admitted"
        );
        assert_eq!(
            strict("prop_1 || prop_1=idle;prop_2=pickup(box)", &catalog)
                .fields()
                .0,
            "formula"
        );
        assert_eq!(
            strict("prop_1 until || prop_1=idle", &catalog).fields().0,
            "formula"
        );
    }

    #[test]
    fn bindings_are_exact_and_distinct() {
        let catalog = catalog();
        for body in [
            "prop_1 || prop_1=idle;prop_1=pickup(box)",
            "prop_1 or prop_2 || prop_1=idle;prop_2=idle",
            "prop_1 || prop_4=idle",
            "prop_1 || prop_1=deliver(dock,box)",
            "prop_1 || prop_1=Idle",
            "prop_1 || prop_1=deliver(box, dock)",
        ] {
            assert_eq!(strict(body, &catalog).fields(), ("binding", "-", "-"));
        }
        assert_eq!(
            strict("globally prop_1 || prop_1=deliver(box,dock)", &catalog)
                .fields()
                .0,
            "admitted"
        );
    }

    #[test]
    fn declared_atom_spelling_does_not_repair_structure_or_bindings() {
        let catalog = catalog();
        let direct = "globally(idle implies next(deliver(box,dock))) || prop_1=idle;prop_2=deliver(box,dock)";
        let named = "globally(prop_1 implies next(prop_2)) || prop_1=idle;prop_2=deliver(box,dock)";
        assert_eq!(strict(direct, &catalog).fields().0, "formula");
        assert_eq!(admit(direct, &catalog, true), strict(named, &catalog));
        for invalid in [
            "globally idle_ || prop_1=idle",
            "globally my-idle || prop_1=idle",
            "pickup(box) || prop_1=idle",
            "globally (idle implies) || prop_1=idle",
        ] {
            assert_eq!(admit(invalid, &catalog, true).fields().0, "formula");
        }
        assert_eq!(
            admit("idle || prop_1=idle;prop_2=idle", &catalog, true)
                .fields()
                .0,
            "binding"
        );
    }
}
