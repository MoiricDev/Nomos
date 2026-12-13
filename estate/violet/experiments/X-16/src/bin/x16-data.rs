#[path = "x16_data/expression.rs"]
mod expression;
#[path = "x16_data/generate.rs"]
mod generate;
#[path = "x16_data/stream.rs"]
mod stream;

use expression::{Case, Choices, Example, Expression, Operator, TruthTable, bits, point};
use generate::{Seen, Stratum, generate, opaque_golden, pool_tables, valid_bits};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, BufRead, BufReader, BufWriter, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::Path;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Request {
    id: String,
    case: Case,
}

#[derive(Serialize)]
struct Oracle {
    id: String,
    case: Case,
    expected: Vec<i32>,
    original_bits: String,
    valid_bits: Vec<String>,
    stratum: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    fixture_id: Option<String>,
}

#[derive(Serialize)]
struct Identity {
    id: String,
    stratum: &'static str,
    #[serde(flatten)]
    grouping: Grouping,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Grouping {
    root: String,
    projection: String,
    behavior: String,
}

#[derive(Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct HistoricalCounts {
    train: usize,
    dev_matched: usize,
    dev_shift: usize,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct HistoricalExclusion {
    schema: String,
    cohort: String,
    counts: HistoricalCounts,
    identities: Vec<Grouping>,
}

#[derive(Serialize)]
struct Pool<'a> {
    id: &'a str,
    projection_sha256: String,
    pool: Vec<String>,
    tie_order: Vec<String>,
}

const FIT_SEEDS: [u64; 5] = [11, 29, 47, 67, 89];
const ORDER_DOMAIN: &[u8] = b"violet/X-16/v1/fit-order\0";
const HISTORICAL_SCHEMA: &str = "violet/X-16/v1.1/historical-exclusion";
const HISTORICAL_COHORT: &str = "X-16 v1 Python development qualification";
const HISTORICAL_COUNTS: HistoricalCounts = HistoricalCounts {
    train: 512,
    dev_matched: 64,
    dev_shift: 64,
};

fn hash_parts(parts: &[&[u8]]) -> [u8; 32] {
    let mut hash = Sha256::new();
    for part in parts {
        hash.update(part);
    }
    hash.finalize().into()
}

fn hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut encoded = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        encoded.push(HEX[(byte >> 4) as usize] as char);
        encoded.push(HEX[(byte & 15) as usize] as char);
    }
    encoded
}

fn is_hex(text: &str, width: usize) -> bool {
    text.len() == width
        && text
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

// Value serializes maps in sorted UTF-8 key order with this manifest's
// serde_json features, so every wire row and digest uses one canonical encoding.
fn canonical(value: &impl Serialize) -> Result<Vec<u8>> {
    Ok(serde_json::to_vec(&serde_json::to_value(value)?)?)
}

fn digest(value: &impl Serialize) -> Result<String> {
    Ok(hex(&hash_parts(&[&canonical(value)?])))
}

fn read_hash(path: &Path) -> Result<String> {
    let mut input = File::open(path)?;
    let mut hash = Sha256::new();
    io::copy(&mut input, &mut hash)?;
    Ok(hex(&hash.finalize()))
}

fn create_output(path: &Path) -> io::Result<BufWriter<File>> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o400)
        .open(path)
        .map(BufWriter::new)
}

fn emit_line(output: &mut impl Write, value: &impl Serialize) -> Result<()> {
    output.write_all(&canonical(value)?)?;
    output.write_all(b"\n")?;
    Ok(())
}

fn write_rows<T: Serialize>(path: &Path, rows: impl IntoIterator<Item = T>) -> Result<()> {
    let mut output = create_output(path)?;
    for row in rows {
        emit_line(&mut output, &row)?;
    }
    output.flush()?;
    Ok(())
}

fn rows_hash<T: Serialize>(rows: impl IntoIterator<Item = T>) -> Result<String> {
    let mut hash = Sha256::new();
    for row in rows {
        emit_line(&mut hash, &row)?;
    }
    Ok(hex(&hash.finalize()))
}

fn pool_manifest(request: &Request) -> Result<Pool<'_>> {
    let case_digest = hash_parts(&[&canonical(&request.case)?]);
    let width = request.case.choices.len();
    let pool: Vec<_> = (0..1 << width).map(|mask| bits(mask, width)).collect();
    let mut tie_order = pool.clone();
    tie_order
        .sort_by_cached_key(|bits| (hash_parts(&[&case_digest, bits.as_bytes()]), bits.clone()));
    Ok(Pool {
        id: &request.id,
        projection_sha256: hex(&case_digest),
        pool,
        tie_order,
    })
}

fn fit_order(order: &[&str], seed: u64) -> Vec<String> {
    let seed = seed.to_le_bytes();
    let mut sorted = order.to_vec();
    sorted.sort_by_cached_key(|id| (hash_parts(&[ORDER_DOMAIN, &seed, id.as_bytes()]), *id));
    sorted.into_iter().map(str::to_owned).collect()
}

#[derive(Deserialize)]
struct GoldenSource {
    repair: Vec<GoldenRow>,
}

#[derive(Deserialize)]
struct GoldenRow {
    id: String,
    choices: Choices,
    public_examples: [Example; 4],
    valid_bits: Vec<String>,
    wrong_witness: Witness,
}

#[derive(Deserialize)]
struct Witness {
    bits: String,
    x: i32,
    y: i32,
    expected: i32,
    actual: i32,
}

fn golden_cases(source: GoldenSource) -> Result<(Vec<Request>, Vec<Oracle>)> {
    use Expression::{ValueSlot, X, Y};
    let (atom, binary) = (Expression::atom, Expression::binary);
    let (fixed, slot) = (Operator::fixed, Operator::slot);
    let cases: [(&str, Expression, fn(i32, i32) -> i32); 3] = [
        (
            "unique-correct-assignment",
            binary(
                slot(2),
                binary(slot(1), binary(slot(0), X, Y), atom("2")),
                atom("1"),
            ),
            |x, y| (x + y) * 2 + 1,
        ),
        (
            "equivalent-assignments",
            binary(
                slot(1),
                binary(slot(0), X, atom("0")),
                binary(slot(2), Y, atom("0")),
            ),
            |x, y| x + y,
        ),
        (
            "public-cases-miss-wrong-patch",
            binary(
                fixed("+"),
                binary(
                    fixed("*"),
                    binary(fixed("*"), ValueSlot { slot: 0 }, X),
                    binary(slot(1), X, atom("0")),
                ),
                binary(slot(2), Y, atom("0")),
            ),
            |x, y| x.pow(3) + y,
        ),
    ];
    if source.repair.len() != cases.len() {
        return Err("frozen golden source layout changed".into());
    }
    let mut requests = Vec::new();
    let mut oracle = Vec::new();
    for (index, (row, (name, ast, evaluate))) in source.repair.into_iter().zip(cases).enumerate() {
        if row.id != name {
            return Err("frozen golden source layout changed".into());
        }
        let case = Case::new(ast, row.choices, row.public_examples);
        case.validate()?;
        let expected: TruthTable = std::array::from_fn(|index| {
            let (x, y) = point(index);
            evaluate(x, y)
        });
        let valid = valid_bits(&pool_tables(&case.ast, &case.choices)?, &expected, 3);
        if valid != row.valid_bits {
            return Err(format!("golden domain validity mismatch for {name}").into());
        }
        if case
            .public_examples
            .iter()
            .any(|sample| evaluate(sample.x, sample.y) != sample.value)
        {
            return Err(format!("golden public example mismatch for {name}").into());
        }
        let Witness {
            bits,
            x,
            y,
            expected: correct,
            actual,
        } = row.wrong_witness;
        let mask = usize::from_str_radix(&bits, 2)?;
        if bits.len() != 3
            || mask >= 8
            || evaluate(x, y) != correct
            || actual == correct
            || case.ast.evaluate(&case.choices, mask, x, y)? != actual
        {
            return Err(format!("golden negative witness mismatch for {name}").into());
        }
        let id = opaque_golden(index as u16);
        requests.push(Request {
            id: id.clone(),
            case: case.clone(),
        });
        oracle.push(Oracle {
            id,
            case,
            expected: expected.to_vec(),
            original_bits: valid[0].clone(),
            valid_bits: valid,
            stratum: "golden",
            fixture_id: Some(row.id),
        });
    }
    Ok((requests, oracle))
}

fn historical_exclusions(path: &Path, declared_hash: &str) -> Result<(Seen, Value)> {
    let bytes = fs::read(path)?;
    let hash = hex(&hash_parts(&[&bytes]));
    if hash != declared_hash {
        return Err("historical exclusion manifest differs from frozen SHA-256".into());
    }
    let manifest: HistoricalExclusion = serde_json::from_slice(&bytes)?;
    let mut encoded = canonical(&manifest)?;
    encoded.push(b'\n');
    if encoded != bytes
        || manifest.schema != HISTORICAL_SCHEMA
        || manifest.cohort != HISTORICAL_COHORT
        || manifest.counts != HISTORICAL_COUNTS
        || manifest.identities.len() != 640
    {
        return Err("historical exclusion manifest format, cohort or counts changed".into());
    }
    let mut seen = Seen::default();
    let mut previous_root = None::<&str>;
    for identity in &manifest.identities {
        if ![&identity.root, &identity.projection, &identity.behavior]
            .iter()
            .all(|key| is_hex(key, 64))
            || previous_root.is_some_and(|previous| previous >= identity.root.as_str())
            || !seen.insert_historical(identity)
        {
            return Err(
                "historical exclusion manifest needs unique sorted canonical grouping keys".into(),
            );
        }
        previous_root = Some(&identity.root);
    }
    Ok((
        seen,
        json!({
            "schema": manifest.schema, "cohort": manifest.cohort, "counts": manifest.counts, "sha256": hash,
        }),
    ))
}

fn save_block(
    output: &Path,
    name: &str,
    strata: &[(Stratum, usize)],
    seen: &mut Seen,
) -> Result<Value> {
    let block = generate(name, strata, seen)?;
    let rows = &block.rows;
    let pools = rows
        .iter()
        .map(|row| pool_manifest(&row.request))
        .collect::<Result<Vec<_>>>()?;
    write_rows(
        &output.join(format!("{name}-public.jsonl")),
        rows.iter().map(|row| &row.request),
    )?;
    write_rows(&output.join(format!("{name}-pools.jsonl")), pools)?;
    write_rows(
        &output.join(format!("{name}-identities.jsonl")),
        rows.iter().map(|row| &row.identity),
    )?;
    write_rows(
        &output.join(format!("{name}-oracle.jsonl")),
        rows.iter().map(|row| &row.oracle),
    )?;
    let order: Vec<_> = rows.iter().map(|row| row.request.id.as_str()).collect();
    if name == "train" {
        write_rows(
            &output.join("train-labels.jsonl"),
            rows.iter().map(|row| {
                json!({
                    "request": &row.request, "valid_bits": &row.oracle.valid_bits,
                })
            }),
        )?;
        let matrix: BTreeMap<_, _> = FIT_SEEDS
            .map(|seed| (seed.to_string(), fit_order(&order, seed)))
            .into_iter()
            .collect();
        let per_seed: BTreeMap<_, _> = matrix
            .iter()
            .map(|(seed, ids)| digest(ids).map(|hash| (seed, hash)))
            .collect::<Result<_>>()?;
        write_rows(
            &output.join("train-fit-order.json"),
            [json!({
                "orders_sha256": digest(&matrix)?, "orders": matrix, "order_sha256": per_seed,
            })],
        )?;
    }
    Ok(json!({ "counts": block.counts, "order_sha256": digest(&order)? }))
}

fn development(golden: &Path, output: &Path, exclude: &Path, exclude_hash: &str) -> Result<()> {
    let (mut seen, historical) = historical_exclusions(exclude, exclude_hash)?;
    let golden_bytes = fs::read(golden)?;
    let (requests, oracle) = golden_cases(serde_json::from_slice(&golden_bytes)?)?;
    DirBuilder::new().mode(0o700).create(output)?;
    write_rows(&output.join("golden-public.jsonl"), &requests)?;
    write_rows(
        &output.join("golden-pools.jsonl"),
        requests
            .iter()
            .map(pool_manifest)
            .collect::<Result<Vec<_>>>()?,
    )?;
    write_rows(&output.join("golden-oracle.jsonl"), &oracle)?;
    let train = save_block(output, "train", &[(Stratum::Matched, 512)], &mut seen)?;
    let dev = save_block(
        output,
        "dev",
        &[(Stratum::Matched, 64), (Stratum::Shift, 64)],
        &mut seen,
    )?;
    create_output(&output.join("empty-train.jsonl"))?.flush()?;

    let mut hashes = BTreeMap::new();
    for entry in fs::read_dir(output)? {
        let path = entry?.path();
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or("invalid output name")?;
        hashes.insert(name.to_owned(), read_hash(&path)?);
    }
    write_rows(
        &output.join("release.json"),
        [json!({
            "golden_source_sha256": hex(&hash_parts(&[&golden_bytes])),
            "historical_exclusion": historical, "train": train, "dev": dev, "artifact_sha256": hashes,
        })],
    )
}

fn inspect_public(input: &Path, output: &Path) -> Result<()> {
    let input = BufReader::new(File::open(input)?);
    let mut output = create_output(output)?;
    let mut ids = BTreeSet::new();
    for (index, line) in input.lines().enumerate() {
        let request: Request = serde_json::from_str(&line?)
            .map_err(|error| format!("public line {} is invalid: {error}", index + 1))?;
        if !is_hex(&request.id, 24) || !ids.insert(request.id.clone()) {
            return Err(format!("invalid or repeated public ID on line {}", index + 1).into());
        }
        request.case.validate()?;
        let width = request.case.choices.len();
        let mismatches: BTreeMap<_, _> = (0..1 << width)
            .map(|mask| {
                request
                    .case
                    .public_mismatches(mask)
                    .map(|count| (bits(mask, width), count))
            })
            .collect::<std::result::Result<_, _>>()?;
        emit_line(
            &mut output,
            &json!({
                "id": request.id, "projection_sha256": digest(&request.case)?, "mismatches": mismatches,
            }),
        )?;
    }
    output.flush()?;
    Ok(())
}

fn qualify_inputs(golden: &Path, exclude: &Path, exclude_hash: &str) -> Result<()> {
    let (_, historical) = historical_exclusions(exclude, exclude_hash)?;
    let golden_bytes = fs::read(golden)?;
    let (requests, oracle) = golden_cases(serde_json::from_slice(&golden_bytes)?)?;
    let pools = requests
        .iter()
        .map(pool_manifest)
        .collect::<Result<Vec<_>>>()?;
    let mut output = io::stdout().lock();
    emit_line(
        &mut output,
        &json!({
            "golden_source_sha256": hex(&hash_parts(&[&golden_bytes])),
            "golden_public_sha256": rows_hash(&requests)?, "golden_oracle_sha256": rows_hash(&oracle)?,
            "golden_pools_sha256": rows_hash(pools)?,
            "golden_cases": requests.len(), "historical_exclusion": historical,
        }),
    )?;
    output.flush()?;
    Ok(())
}

fn run() -> Result<()> {
    let arguments: Vec<OsString> = std::env::args_os().skip(1).collect();
    match arguments.as_slice() {
        [mode, golden, output, flag, exclude, hash] if mode == "development" && flag == "--exclude" => {
            development(Path::new(golden), Path::new(output), Path::new(exclude), hash.to_str().ok_or("invalid SHA-256")?)
        }
        [mode, input, output] if mode == "inspect-public" => inspect_public(Path::new(input), Path::new(output)),
        [mode, golden, exclude, hash] if mode == "qualify-inputs" => {
            qualify_inputs(Path::new(golden), Path::new(exclude), hash.to_str().ok_or("invalid SHA-256")?)
        }
        _ => Err("usage: x16-data development GOLDEN_EXPECTED OUTPUT --exclude MANIFEST SHA256\n       x16-data inspect-public PUBLIC_JSONL OUTPUT_JSONL\n       x16-data qualify-inputs GOLDEN_EXPECTED MANIFEST SHA256".into()),
    }
}

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("x16-data: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use expression::DOMAIN_SIZE;

    #[test]
    fn grouping_agrees_with_independent_public_fixture() -> Result<()> {
        let root = Expression::binary(Operator::fixed("+"), Expression::X, Expression::atom("42"));
        let projected = Expression::binary(
            Operator::slot(0),
            Expression::ValueSlot { slot: 1 },
            Expression::atom("42"),
        );
        let choices = [["+".into(), "-".into()], ["x".into(), "7".into()]];
        assert_eq!(canonical(&root.shape(&[]))?, br#""(sum|literal|var)""#);
        assert_eq!(
            canonical(&projected.shape(&choices))?,
            br#""(hole:+,-|hole:literal,var|literal)""#
        );
        let root_table = root.truth_table(&[], 0)?;
        let pool = pool_tables(&projected, &choices)?;
        for (index, x) in (0..DOMAIN_SIZE).map(|index| (index, point(index).0)) {
            assert_eq!(root_table[index], x + 42);
            assert_eq!(
                pool.iter().map(|table| table[index]).collect::<Vec<_>>(),
                [x + 42, 49, x - 42, -35]
            );
        }
        let branch = Expression::branch(
            Operator::fixed(">"),
            Expression::X,
            Expression::atom("2"),
            Expression::X,
            Expression::atom("2"),
        );
        assert_eq!(branch.shape(&[]), "(if|order|literal|var|literal|var)");
        Ok(())
    }

    #[test]
    fn inactive_branch_overflow_invalidates_an_assignment() {
        let ast = Expression::branch(
            Operator::fixed("=="),
            Expression::atom("0"),
            Expression::atom("0"),
            Expression::atom("0"),
            Expression::binary(
                Operator::fixed("+"),
                Expression::Literal { value: i32::MAX },
                Expression::atom("1"),
            ),
        );
        assert!(matches!(
            ast.truth_table(&[], 0),
            Err(expression::EvalError::Overflow)
        ));
    }
}
