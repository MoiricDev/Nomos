mod motion;

use std::collections::HashSet;
use std::error::Error;
use std::fs;
use std::io::{self, Write};
use std::path::Path;

use motion::{GrayFrame, Votes, pair_votes};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const FRAME_COUNT: usize = 16;
const MODES: [(&str, [usize; FRAME_COUNT]); 3] = [
    (
        "ordered",
        [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
    ),
    (
        "reversed",
        [15, 14, 13, 12, 11, 10, 9, 8, 7, 6, 5, 4, 3, 2, 1, 0],
    ),
    (
        "interior_scrambled",
        [0, 14, 13, 12, 11, 10, 9, 8, 7, 6, 5, 4, 3, 2, 1, 15],
    ),
];

type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Clip {
    id: String,
    width: usize,
    height: usize,
    frames: usize,
    rgb_sha256: String,
}

#[derive(Serialize)]
struct Prediction<'a> {
    id: &'a str,
    mode: &'static str,
    direction: Option<u8>,
    score: f64,
    down_votes: u64,
    up_votes: u64,
    frame_indices: [usize; FRAME_COUNT],
    source_rgb_sha256: &'a str,
    transformed_rgb_sha256: String,
}

fn read_regular(path: &Path, expected_bytes: Option<usize>) -> Result<Vec<u8>> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_file() || expected_bytes.is_some_and(|bytes| bytes as u64 != metadata.len()) {
        return Err(format!("invalid file type or extent for {}", path.display()).into());
    }
    let bytes = fs::read(path)?;
    if bytes.len() as u64 != metadata.len() {
        return Err(format!("changed file extent for {}", path.display()).into());
    }
    Ok(bytes)
}

fn predict_clip<'a>(input: &Path, clip: &'a Clip) -> Result<Vec<Prediction<'a>>> {
    if clip.frames != FRAME_COUNT || !GrayFrame::supports_extent(clip.width, clip.height) {
        return Err(format!("invalid frame count or dimensions for {}", clip.id).into());
    }

    let stride = clip
        .width
        .checked_mul(clip.height)
        .and_then(|area| area.checked_mul(3))
        .ok_or("frame extent overflow")?;
    let bytes = stride
        .checked_mul(FRAME_COUNT)
        .ok_or("clip extent overflow")?;
    let raw = read_regular(&input.join(format!("{}.rgb", clip.id)), Some(bytes))?;
    if format!("{:x}", Sha256::digest(&raw)) != clip.rgb_sha256 {
        return Err(format!("RGB SHA-256 mismatch for {}", clip.id).into());
    }

    let source_frames: Vec<_> = raw.chunks_exact(stride).collect();
    let frames: Vec<_> = source_frames
        .iter()
        .map(|rgb| GrayFrame::from_rgb(clip.width, clip.height, rgb))
        .collect();
    let mut cached = [[None; FRAME_COUNT]; FRAME_COUNT];

    let mut predictions = Vec::with_capacity(MODES.len());
    for (mode, frame_indices) in MODES {
        let mut votes = Votes::default();
        for edge in frame_indices.windows(2) {
            let (from, to) = (edge[0], edge[1]);
            let pair =
                *cached[from][to].get_or_insert_with(|| pair_votes(&frames[from], &frames[to]));
            cached[to][from] = Some(pair.flipped());
            votes.add(pair);
        }
        let mut transformed = Sha256::new();
        for index in frame_indices {
            transformed.update(source_frames[index]);
        }
        predictions.push(Prediction {
            id: &clip.id,
            mode,
            direction: votes.direction(),
            score: votes.score(),
            down_votes: votes.down,
            up_votes: votes.up,
            frame_indices,
            source_rgb_sha256: &clip.rgb_sha256,
            transformed_rgb_sha256: format!("{:x}", transformed.finalize()),
        });
    }
    Ok(predictions)
}

fn predict_all(input: &Path, manifest_sha256: &str) -> Result<()> {
    let manifest = read_regular(&input.join("clips.json"), None)?;
    if format!("{:x}", Sha256::digest(&manifest)) != manifest_sha256 {
        return Err("clips.json SHA-256 mismatch".into());
    }
    let clips: Vec<Clip> = serde_json::from_slice(&manifest)?;
    let mut ids = HashSet::with_capacity(clips.len());
    if clips.is_empty()
        || !clips.iter().all(|clip| {
            !clip.id.is_empty()
                && clip
                    .id
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
                && ids.insert(&clip.id)
        })
    {
        return Err("empty manifest or invalid or duplicate clip ID".into());
    }
    let mut predictions = Vec::with_capacity(clips.len() * MODES.len());
    for clip in &clips {
        predictions.extend(predict_clip(input, clip)?);
    }

    let mut output = io::stdout().lock();
    for row in predictions {
        serde_json::to_writer(&mut output, &row)?;
        writeln!(output)?;
    }
    output.flush()?;
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [input, digest] = args.as_slice() else {
        return Err("usage: x29-direction-pixels INPUT_DIR MANIFEST_SHA256".into());
    };
    predict_all(
        Path::new(input),
        digest.to_str().ok_or("invalid manifest SHA-256")?,
    )
}
