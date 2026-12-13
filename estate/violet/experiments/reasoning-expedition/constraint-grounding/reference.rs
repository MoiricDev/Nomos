//! Unicode 18.0.0 default grapheme boundaries (UAX #29, revision 49).
//! https://www.unicode.org/reports/tr29/tr29-49.html#Grapheme_Cluster_Boundary_Rules

use std::env;
use std::fs;
use std::io::{self, BufRead, BufWriter, Write};
use std::path::Path;
use std::process::ExitCode;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Gcb {
    #[default]
    Other,
    Cr,
    Lf,
    Control,
    Extend,
    Zwj,
    RegionalIndicator,
    Prepend,
    SpacingMark,
    L,
    V,
    T,
    Lv,
    Lvt,
}

impl Gcb {
    fn from_ucd(value: &str) -> Option<Self> {
        Some(match value {
            "Other" => Self::Other,
            "CR" => Self::Cr,
            "LF" => Self::Lf,
            "Control" => Self::Control,
            "Extend" => Self::Extend,
            "ZWJ" => Self::Zwj,
            "Regional_Indicator" => Self::RegionalIndicator,
            "Prepend" => Self::Prepend,
            "SpacingMark" => Self::SpacingMark,
            "L" => Self::L,
            "V" => Self::V,
            "T" => Self::T,
            "LV" => Self::Lv,
            "LVT" => Self::Lvt,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum InCb {
    #[default]
    None,
    Consonant,
    Extend,
    Linker,
}

#[derive(Clone, Copy, Default)]
struct Properties {
    gcb: Gcb,
    incb: InCb,
    extended_pictographic: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Variant {
    Extended,
    Legacy,
    StaleIndic,
}

#[derive(Clone, Copy)]
enum UcdFile {
    GraphemeBreak,
    DerivedCore,
    Emoji,
}

enum PropertyValue {
    GraphemeBreak(Gcb),
    IndicConjunctBreak(InCb),
    ExtendedPictographic,
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

fn code_point(text: &str) -> Option<u32> {
    if text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        u32::from_str_radix(text, 16)
            .ok()
            .filter(|&cp| cp <= 0x10FFFF)
    } else {
        None
    }
}

fn range(text: &str) -> Option<std::ops::RangeInclusive<usize>> {
    let (first, last) = text.split_once("..").unwrap_or((text, text));
    let (first, last) = (code_point(first)? as usize, code_point(last)? as usize);
    (first <= last).then_some(first..=last)
}

fn load(path: &Path, kind: UcdFile, table: &mut [Properties]) -> io::Result<()> {
    let text = fs::read_to_string(path)?;
    let header = text.lines().next();
    let version_matches = match kind {
        UcdFile::GraphemeBreak => header == Some("# GraphemeBreakProperty-18.0.0.txt"),
        UcdFile::DerivedCore => header == Some("# DerivedCoreProperties-18.0.0.txt"),
        UcdFile::Emoji => {
            header == Some("# emoji-data.txt")
                && text.lines().any(|line| line == "# Version: 18.0.0")
        }
    };
    if !version_matches {
        return Err(invalid(format!(
            "{} has an unexpected Unicode version header",
            path.display()
        )));
    }

    let mut selected = 0;
    for (index, raw) in text.lines().enumerate() {
        let record = raw.split('#').next().unwrap_or_default().trim();
        if record.is_empty() {
            continue;
        }
        let malformed = || {
            invalid(format!(
                "{}:{} has a malformed property record",
                path.display(),
                index + 1
            ))
        };
        let (code_points, fields) = record.split_once(';').ok_or_else(malformed)?;
        let value = match kind {
            UcdFile::GraphemeBreak => {
                let value = Gcb::from_ucd(fields.trim()).ok_or_else(malformed)?;
                PropertyValue::GraphemeBreak(value)
            }
            UcdFile::DerivedCore => {
                let (property, value) = fields.split_once(';').unwrap_or((fields, ""));
                if property.trim() != "InCB" {
                    continue;
                }
                let value = match value.trim() {
                    "None" => InCb::None,
                    "Consonant" => InCb::Consonant,
                    "Extend" => InCb::Extend,
                    "Linker" => InCb::Linker,
                    _ => return Err(malformed()),
                };
                PropertyValue::IndicConjunctBreak(value)
            }
            UcdFile::Emoji => {
                if fields.trim() != "Extended_Pictographic" {
                    continue;
                }
                PropertyValue::ExtendedPictographic
            }
        };
        let code_points = range(code_points.trim()).ok_or_else(malformed)?;
        for properties in &mut table[code_points] {
            match value {
                PropertyValue::GraphemeBreak(value) => properties.gcb = value,
                PropertyValue::IndicConjunctBreak(value) => properties.incb = value,
                PropertyValue::ExtendedPictographic => properties.extended_pictographic = true,
            }
        }
        selected += 1;
    }
    if selected == 0 {
        return Err(invalid(format!(
            "{} has no relevant property records",
            path.display()
        )));
    }
    Ok(())
}

fn indic_link(left: &[Properties], variant: Variant) -> bool {
    let mut context = left.iter().rev().map(|prop| prop.incb);
    if context.find(|&value| value != InCb::Extend) != Some(InCb::Linker) {
        return false;
    }
    variant != Variant::StaleIndic
        || context.find(|value| !matches!(value, InCb::Extend | InCb::Linker))
            == Some(InCb::Consonant)
}

fn interior_break(left: &[Properties], right: Properties, variant: Variant, odd_ri: bool) -> bool {
    use Gcb::*;

    let prior = left[left.len() - 1];
    let extended = variant != Variant::Legacy;
    match (prior.gcb, right.gcb) {
        (Cr, Lf) => false,                     // GB3
        (Control | Cr | Lf, _) => true,        // GB4
        (_, Control | Cr | Lf) => true,        // GB5
        (L, L | V | Lv | Lvt) => false,        // GB6
        (Lv | V, V | T) => false,              // GB7
        (Lvt | T, T) => false,                 // GB8
        (_, Extend | Zwj) => false,            // GB9
        (_, SpacingMark) if extended => false, // GB9a
        (Prepend, _) if extended => false,     // GB9b
        _ if extended && right.incb == InCb::Consonant && indic_link(left, variant) => false, // GB9c
        (Zwj, _)
            if right.extended_pictographic
                && left[..left.len() - 1]
                    .iter()
                    .rev()
                    .find(|prop| prop.extended_pictographic || prop.gcb != Extend)
                    .is_some_and(|prop| prop.extended_pictographic) =>
        {
            false
        } // GB11
        (RegionalIndicator, RegionalIndicator) if odd_ri => false, // GB12/13
        _ => true,                                                 // GB999
    }
}

fn break_bits(properties: &[Properties], variant: Variant) -> Vec<u8> {
    let mut bits = Vec::with_capacity(properties.len() + 2);
    bits.push(b'1'); // GB1
    let mut odd_ri = false;
    for (i, &right) in properties.iter().enumerate() {
        if i != 0 {
            bits.push(
                if interior_break(&properties[..i], right, variant, odd_ri) {
                    b'1'
                } else {
                    b'0'
                },
            );
        }
        odd_ri = right.gcb == Gcb::RegionalIndicator && !odd_ri;
    }
    bits.push(b'1'); // GB2
    bits.push(b'\n');
    bits
}

fn run() -> io::Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [variant, grapheme_break, derived_core, emoji] = args.as_slice() else {
        return Err(invalid(
            "expected a variant followed by three UCD file paths",
        ));
    };
    let variant = match variant.to_str() {
        Some("--extended") => Variant::Extended,
        Some("--legacy") => Variant::Legacy,
        Some("--stale-indic") => Variant::StaleIndic,
        _ => return Err(invalid("expected --extended, --legacy or --stale-indic")),
    };
    let mut table = vec![Properties::default(); 0x110000];
    load(
        Path::new(grapheme_break),
        UcdFile::GraphemeBreak,
        &mut table,
    )?;
    load(Path::new(derived_core), UcdFile::DerivedCore, &mut table)?;
    load(Path::new(emoji), UcdFile::Emoji, &mut table)?;

    let mut output = BufWriter::new(io::stdout().lock());
    let mut saw_line = false;
    for (i, line) in io::stdin().lock().lines().enumerate() {
        let line = line?;
        let properties: Vec<_> = line
            .split_ascii_whitespace()
            .map(|token| {
                code_point(token)
                    .and_then(char::from_u32)
                    .map(|scalar| table[scalar as usize])
                    .ok_or_else(|| {
                        invalid(format!(
                            "stdin line {} has an invalid scalar {token:?}",
                            i + 1
                        ))
                    })
            })
            .collect::<io::Result<_>>()?;
        if properties.is_empty() {
            return Err(invalid(format!("stdin line {} has no scalars", i + 1)));
        }
        output.write_all(&break_bits(&properties, variant))?;
        saw_line = true;
    }
    if !saw_line {
        return Err(invalid("stdin has no scalar lines"));
    }
    output.flush()
}

fn main() -> ExitCode {
    if let Err(error) = run() {
        eprintln!(
            "{error}\nUsage: reference (--extended | --legacy | --stale-indic) GRAPHEME_BREAK_PROPERTY DERIVED_CORE_PROPERTIES EMOJI_DATA"
        );
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
