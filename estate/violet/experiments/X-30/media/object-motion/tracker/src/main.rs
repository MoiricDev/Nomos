mod matching;

use std::collections::HashSet;
use std::env;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use matching::{Image, track};

const WIDTH: usize = 256;
const HEIGHT: usize = 144;
const SLOTS: usize = 31;
const FRAME_BYTES: usize = WIDTH * HEIGHT * 3;
const CLIP_BYTES: usize = FRAME_BYTES * SLOTS;
const MANIFEST_LIMIT: usize = 1024 * 1024;
const MILLION: u32 = 1_000_000;
const CHECKPOINTS: [usize; 4] = [0, 10, 20, 30];

type PpmBox = [u32; 4];
type Predictions = [Option<PpmBox>; CHECKPOINTS.len()];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema: String,
    cases: Vec<Case>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    id: String,
    width: usize,
    height: usize,
    frames: usize,
    rgb_sha256: String,
    seed_ppm: PpmBox,
}

#[derive(Serialize)]
struct ResultRow {
    id: String,
    rgb_sha256: String,
    arms: Arms,
}

#[derive(Serialize)]
struct Arms {
    #[serde(rename = "static")]
    stationary: Predictions,
    anchor: Predictions,
    sequential: Predictions,
}

fn main() -> ExitCode {
    if let Err(error) = run() {
        eprintln!("x30-object-motion-tracker: {error}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args_os().skip(1);
    let (Some(input), Some(digest), None) = (args.next(), args.next(), args.next()) else {
        return Err("usage: x30-object-motion-tracker INPUT_DIR MANIFEST_SHA256".into());
    };
    let digest = digest.to_str().ok_or("invalid manifest SHA-256")?;
    if !valid_sha256(digest) {
        return Err("invalid manifest SHA-256".into());
    }
    let rows = evaluate(&PathBuf::from(input), digest)?;
    let mut stdout = io::BufWriter::new(io::stdout().lock());
    for row in rows {
        serde_json::to_writer(&mut stdout, &row)?;
        stdout.write_all(b"\n")?;
    }
    stdout.flush()?;
    Ok(())
}

fn evaluate(
    input: &Path,
    manifest_hash: &str,
) -> Result<Vec<ResultRow>, Box<dyn std::error::Error>> {
    let manifest = read_bounded(&input.join("clips.json"), MANIFEST_LIMIT)?;
    verify_sha256(&manifest, manifest_hash, "clips.json")?;
    let manifest: Manifest = serde_json::from_slice(&manifest)?;
    if manifest.schema != "violet-object-motion-input-v1" || manifest.cases.is_empty() {
        return Err("invalid manifest schema or empty cases".into());
    }
    let mut seen = HashSet::new();
    for case in &manifest.cases {
        let suffix = case.id.strip_prefix("case-").unwrap_or_default();
        if suffix.len() != 3 || !suffix.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(format!("invalid case ID {:?}", case.id).into());
        }
        if !seen.insert(&case.id) {
            return Err(format!("duplicate case {}", case.id).into());
        }
        if (case.width, case.height, case.frames) != (WIDTH, HEIGHT, SLOTS)
            || !valid_box(case.seed_ppm)
            || !valid_sha256(&case.rgb_sha256)
        {
            return Err(format!("invalid input metadata for {}", case.id).into());
        }
    }
    let mut rows = Vec::with_capacity(manifest.cases.len());
    for case in manifest.cases {
        let file = format!("{}.rgb", case.id);
        let rgb = read_bounded(&input.join(&file), CLIP_BYTES)?;
        if rgb.len() != CLIP_BYTES {
            return Err(format!("invalid byte length for {file}").into());
        }
        verify_sha256(&rgb, &case.rgb_sha256, &file)?;
        let frames: Vec<_> = rgb.chunks_exact(FRAME_BYTES).map(Image::decode).collect();
        let (anchor, sequential) = track(&frames, case.seed_ppm);
        rows.push(ResultRow {
            id: case.id,
            rgb_sha256: case.rgb_sha256,
            arms: Arms {
                stationary: [Some(case.seed_ppm); CHECKPOINTS.len()],
                anchor,
                sequential,
            },
        });
    }
    Ok(rows)
}

fn read_bounded(path: &Path, bound: usize) -> io::Result<Vec<u8>> {
    if !fs::symlink_metadata(path)?.file_type().is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("expected a regular file at {}", path.display()),
        ));
    }
    let mut bytes = Vec::new();
    File::open(path)?
        .take(bound as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > bound {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("file exceeds byte limit at {}", path.display()),
        ));
    }
    Ok(bytes)
}

fn valid_sha256(hex: &str) -> bool {
    hex.len() == 64
        && hex
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

fn verify_sha256(bytes: &[u8], expected: &str, name: &str) -> io::Result<()> {
    if format!("{:x}", Sha256::digest(bytes)) != expected {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("SHA-256 mismatch for {name}"),
        ));
    }
    Ok(())
}

fn valid_box([left, top, right, bottom]: PpmBox) -> bool {
    left < right && top < bottom && right <= MILLION && bottom <= MILLION
}
