//! Scan a pinned Qwen checkpoint's final MLP output columns and patch frozen BF16 words.
use std::error::Error;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::process::Command;
use std::thread;

const WIDTH: usize = 896;
const CHANNELS: usize = 4864;
const ROWS: usize = 73;
const SWEEP: [f64; 6] = [-2.0, -1.0, -0.5, 0.5, 1.0, 2.0];
const EPSILON: f64 = 1e-6;
const WORKERS: usize = 6;
const TENSOR: &str = "model.layers.23.mlp.down_proj.weight";
const PARENT_SHA: &str = "f9523886352217ded3aeeef552b381af79d568c6d49a4b9e423288cea56b0a44";
// The pinned full-checkpoint digest authenticates this safetensors header and layout.
const TENSOR_OFFSET: u64 = 32_288 + 749_467_392;
const CHECKPOINT_SIZE: u64 = 988_097_824;

type Outcome<T> = Result<T, Box<dyn Error>>;

fn take<const N: usize>(data: &mut impl Read) -> io::Result<[u8; N]> {
    let mut buffer = [0; N];
    data.read_exact(&mut buffer)?;
    Ok(buffer)
}

fn read_u32(data: &mut impl Read) -> io::Result<usize> {
    Ok(u32::from_le_bytes(take(data)?) as usize)
}

fn read_f32(data: &mut impl Read) -> Outcome<f64> {
    let value = f64::from(f32::from_le_bytes(take(data)?));
    if !value.is_finite() {
        return Err("nonfinite FP32 trace value".into());
    }
    Ok(value)
}

fn read_words(data: &mut impl Read, count: usize) -> Outcome<Vec<u16>> {
    let mut bytes = vec![0; 2 * count];
    data.read_exact(&mut bytes)?;
    bytes
        .chunks_exact(2)
        .map(|c| {
            let word = u16::from_le_bytes([c[0], c[1]]);
            if word & 0x7f80 == 0x7f80 {
                return Err("nonfinite BF16 word".into());
            }
            Ok(word)
        })
        .collect()
}

fn decode(word: u16) -> f64 {
    f64::from(f32::from_bits(u32::from(word) << 16))
}

fn round_bf16(value: f64) -> u16 {
    // Use FP64 distances on both sides of the BF16 midpoint. Rounding through
    // FP32 directly can turn a non-tie into an exact halfway case.
    let magnitude = value.abs();
    let base = ((magnitude as f32).to_bits() >> 16) as u16;
    let neighbor = if magnitude >= decode(base) {
        base + 1
    } else {
        base - 1
    };
    let base_error = (magnitude - decode(base)).abs();
    let neighbor_error = (magnitude - decode(neighbor)).abs();
    let chosen = if neighbor_error < base_error || (neighbor_error == base_error && base % 2 != 0) {
        neighbor
    } else {
        base
    };
    chosen | if value.is_sign_negative() { 0x8000 } else { 0 }
}

fn dot(left: &[f64], right: &[f64]) -> f64 {
    // Independent lanes let the compiler vectorize while preserving a fixed
    // summation order. The tail also permits small analytical unit cases.
    assert_eq!(left.len(), right.len());
    let mut sums = [0.0; 8];
    let pairs = left.chunks_exact(8).zip(right.chunks_exact(8));
    for (left, right) in pairs {
        for i in 0..8 {
            sums[i] += left[i] * right[i];
        }
    }
    let end = left.len() / 8 * 8;
    sums.into_iter().sum::<f64>()
        + left[end..]
            .iter()
            .zip(&right[end..])
            .map(|(x, y)| x * y)
            .sum::<f64>()
}

fn unit(vector: &[f64]) -> Vec<f64> {
    let norm = dot(vector, vector).sqrt();
    assert!(norm.is_finite() && norm > 0.0);
    vector.iter().map(|x| x / norm).collect()
}

struct Row {
    pair: usize,
    target: usize,
    native_margin: f64,
    residual: Vec<f64>,
    activation: Vec<f64>,
    squared_norm: f64,
    numerator: f64,
}

struct Trace {
    token_ids: [usize; 4],
    readouts: [Vec<f64>; 2],
    weights: Vec<u16>,
    sham_signs: Vec<f64>,
    rows: Vec<Row>,
}

fn trace(data: &mut impl Read) -> Outcome<Trace> {
    if &take::<8>(data)? != b"VWSP0001"
        || read_u32(data)? != ROWS
        || read_u32(data)? != WIDTH
        || read_u32(data)? != CHANNELS
    {
        return Err("invalid trace header".into());
    }
    let mut token_ids = [0; 4];
    for token in &mut token_ids {
        *token = read_u32(data)?;
    }
    if token_ids != [10, 12, 418, 5824] {
        return Err(format!("unexpected bare operator token IDs: {token_ids:?}").into());
    }
    if f64::from_le_bytes(take(data)?) != EPSILON {
        return Err("unexpected RMS epsilon".into());
    }
    let readout_words = read_words(data, 5 * WIDTH)?;
    let readouts = [0, 1].map(|pair| {
        (0..WIDTH)
            .map(|i| {
                let multiplier = decode(readout_words[i]);
                let left = decode(readout_words[(1 + 2 * pair) * WIDTH + i]);
                let right = decode(readout_words[(2 + 2 * pair) * WIDTH + i]);
                multiplier * (left - right)
            })
            .collect::<Vec<_>>()
    });
    let weights = read_words(data, WIDTH * CHANNELS)?;
    let sham_signs = take::<WIDTH>(data)?
        .into_iter()
        .map(|bit| match bit {
            0 => Ok(-1.0),
            1 => Ok(1.0),
            _ => Err("invalid sham sign encoding"),
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut rows = Vec::with_capacity(ROWS);
    for _ in 0..ROWS {
        let pair = read_u32(data)?;
        let target = read_u32(data)?;
        if pair > 1 || target > 1 {
            return Err("invalid calibration labels".into());
        }
        let native_margin = read_f32(data)? - read_f32(data)?;
        let residual = (0..WIDTH)
            .map(|_| read_f32(data))
            .collect::<Outcome<Vec<_>>>()?;
        let activation = (0..CHANNELS)
            .map(|_| read_f32(data))
            .collect::<Outcome<Vec<_>>>()?;
        let squared_norm = dot(&residual, &residual);
        let numerator = dot(&residual, &readouts[pair]);
        rows.push(Row {
            pair,
            target,
            native_margin,
            residual,
            activation,
            squared_norm,
            numerator,
        });
    }
    if data.read(&mut [0])? != 0 {
        return Err("trailing trace bytes".into());
    }
    Ok(Trace {
        token_ids,
        readouts,
        weights,
        sham_signs,
        rows,
    })
}

fn softplus(value: f64) -> f64 {
    value.max(0.0) + (-value.abs()).exp().ln_1p()
}

fn loss(row: &Row, margin: f64) -> f64 {
    let correct_margin = if row.target == 0 { margin } else { -margin };
    softplus(-correct_margin)
}

fn rms_margin(numerator: f64, squared_norm: f64, width: usize, eps: f64) -> f64 {
    numerator / (squared_norm / width as f64 + eps).sqrt()
}

fn candidate_margin(row: &Row, a: f64, hd: f64, dd: f64, db: f64) -> f64 {
    rms_margin(
        row.numerator + a * db,
        row.squared_norm + a * (2.0 * hd + a * dd),
        WIDTH,
        EPSILON,
    )
}

struct Candidate {
    direction: usize,
    channel: usize,
    dose: usize,
    loss: f64,
}

impl Candidate {
    fn precedes(&self, other: &Self) -> bool {
        self.loss
            .total_cmp(&other.loss)
            .then_with(|| {
                (self.direction, self.channel, self.dose).cmp(&(
                    other.direction,
                    other.channel,
                    other.dose,
                ))
            })
            .is_lt()
    }
}

fn form_delta(original: &[u16], direction: &[f64], alpha: f64, delta: &mut [f64]) {
    for ((dest, &old), &value) in delta.iter_mut().zip(original).zip(direction) {
        *dest = decode(round_bf16(decode(old) - alpha * value)) - decode(old);
    }
}

fn readout_deltas(trace: &Trace, delta: &[f64]) -> (f64, [f64; 2]) {
    (
        dot(delta, delta),
        [
            dot(delta, &trace.readouts[0]),
            dot(delta, &trace.readouts[1]),
        ],
    )
}

fn scan(trace: &Trace, directions: &[Vec<f64>; 2], start: usize, end: usize) -> Candidate {
    let mut best = Candidate {
        direction: 0,
        channel: 0,
        dose: 0,
        loss: f64::INFINITY,
    };
    let mut delta = [0.0; WIDTH];
    for (direction, u) in directions.iter().enumerate() {
        for channel in start..end {
            let old = &trace.weights[channel * WIDTH..(channel + 1) * WIDTH];
            for (dose, alpha) in SWEEP.into_iter().enumerate() {
                form_delta(old, u, alpha, &mut delta);
                let (dd, db) = readout_deltas(trace, &delta);
                let total: f64 = trace
                    .rows
                    .iter()
                    .map(|row| {
                        let margin = candidate_margin(
                            row,
                            row.activation[channel],
                            dot(&row.residual, &delta),
                            dd,
                            db[row.pair],
                        );
                        loss(row, margin)
                    })
                    .sum();
                let candidate = Candidate {
                    direction,
                    channel,
                    dose,
                    loss: total / ROWS as f64,
                };
                if candidate.precedes(&best) {
                    best = candidate;
                }
            }
        }
    }
    best
}

struct Edit {
    direction: Vec<f64>,
    words: Vec<u16>,
    delta: Vec<f64>,
    margins: Vec<f64>,
}

fn materialize(
    trace: &Trace,
    selected: &Candidate,
    direction: Vec<f64>,
    old: &[u16],
) -> Outcome<Edit> {
    let alpha = SWEEP[selected.dose];
    let words: Vec<u16> = old
        .iter()
        .zip(&direction)
        .map(|(&word, x)| round_bf16(decode(word) - alpha * x))
        .collect();
    let delta: Vec<f64> = old
        .iter()
        .zip(&words)
        .map(|(&old, &new)| decode(new) - decode(old))
        .collect();
    let margins: Vec<_> = trace
        .rows
        .iter()
        .map(|row| {
            // Reconstruct the full residual here as an independent check on the
            // quadratic RMS denominator used in every ranking calculation.
            let edited: Vec<_> = row
                .residual
                .iter()
                .zip(&delta)
                .map(|(r, d)| r + row.activation[selected.channel] * d)
                .collect();
            rms_margin(
                dot(&edited, &trace.readouts[row.pair]),
                dot(&edited, &edited),
                WIDTH,
                EPSILON,
            )
        })
        .collect();
    let (dd, db) = readout_deltas(trace, &delta);
    for (row, full) in trace.rows.iter().zip(&margins) {
        let predicted = candidate_margin(
            row,
            row.activation[selected.channel],
            dot(&row.residual, &delta),
            dd,
            db[row.pair],
        );
        if !full.is_finite() || (full - predicted).abs() > 1e-10 * (1.0 + full.abs()) {
            return Err("direct residual and quadratic contraction disagree".into());
        }
    }
    Ok(Edit {
        direction,
        words,
        delta,
        margins,
    })
}

fn stats(margins: &[f64], rows: &[Row]) -> (f64, usize) {
    let total: f64 = rows
        .iter()
        .zip(margins)
        .map(|(row, &margin)| loss(row, margin))
        .sum();
    let correct = rows
        .iter()
        .zip(margins)
        .filter(|(row, margin)| usize::from(**margin < 0.0) == row.target)
        .count();
    (total / ROWS as f64, correct)
}

fn emit_edit(
    out: &mut impl Write,
    edit: &Edit,
    trace: &Trace,
    old: &[u16],
    baseline: &[f64],
) -> Outcome<()> {
    let (mean_loss, correct) = stats(&edit.margins, &trace.rows);
    let changed = old.iter().zip(&edit.words).filter(|(a, b)| a != b).count();
    let loss_change: Vec<_> = trace
        .rows
        .iter()
        .zip(baseline)
        .zip(&edit.margins)
        .map(|((row, &base), &after)| loss(row, after) - loss(row, base))
        .collect();
    let gain = (0..ROWS)
        .min_by(|&i, &j| loss_change[i].total_cmp(&loss_change[j]))
        .unwrap();
    let harm = (0..ROWS)
        .max_by(|&i, &j| loss_change[i].total_cmp(&loss_change[j]))
        .unwrap();
    write!(
        out,
        "{{\"mean_loss\":{mean_loss:?},\"correct\":{correct},\"changed_words\":{changed},"
    )?;
    write!(
        out,
        "\"realized_norm\":{:?},\"column_bits\":{:?},\"direction\":{:?},",
        dot(&edit.delta, &edit.delta).sqrt(),
        edit.words,
        edit.direction
    )?;
    write!(
        out,
        "\"largest_loss_gain_row\":{gain},\"largest_loss_harm_row\":{harm},\"raw_examples\":["
    )?;
    let mut indices: Vec<_> = (0..WIDTH).collect();
    indices.sort_unstable_by(|&a, &b| {
        edit.delta[b]
            .abs()
            .total_cmp(&edit.delta[a].abs())
            .then(a.cmp(&b))
    });
    for (example, &i) in indices.iter().take(5).enumerate() {
        if example != 0 {
            write!(out, ",")?;
        }
        write!(
            out,
            "{{\"coordinate\":{i},\"before_bf16\":\"0x{:04x}\",\"after_bf16\":\"0x{:04x}\",\"before\":{:?},\"after\":{:?},\"delta\":{:?},\"direction\":{:?}}}",
            old[i],
            edit.words[i],
            decode(old[i]),
            decode(edit.words[i]),
            edit.delta[i],
            edit.direction[i]
        )?;
    }
    write!(out, "]}}")?;
    Ok(())
}

fn fit() -> Outcome<()> {
    let trace = trace(&mut BufReader::new(io::stdin().lock()))?;
    let directions = [unit(&trace.readouts[0]), unit(&trace.readouts[1])];
    let selected = thread::scope(|scope| {
        let mut workers = Vec::new();
        for worker in 0..WORKERS {
            let trace = &trace;
            let directions = &directions;
            workers.push(scope.spawn(move || {
                scan(
                    trace,
                    directions,
                    worker * CHANNELS / WORKERS,
                    (worker + 1) * CHANNELS / WORKERS,
                )
            }));
        }
        workers
            .into_iter()
            .map(|worker| worker.join().unwrap())
            .reduce(|a, b| if b.precedes(&a) { b } else { a })
            .unwrap()
    });
    let u = &directions[selected.direction];
    let projection = dot(&trace.sham_signs, u);
    let orthogonal: Vec<_> = trace
        .sham_signs
        .iter()
        .zip(u)
        .map(|(s, u)| s - projection * u)
        .collect();
    let old = &trace.weights[selected.channel * WIDTH..(selected.channel + 1) * WIDTH];
    let target = materialize(&trace, &selected, u.clone(), old)?;
    let sham = materialize(&trace, &selected, unit(&orthogonal), old)?;
    let baseline: Vec<_> = trace
        .rows
        .iter()
        .map(|r| rms_margin(r.numerator, r.squared_norm, WIDTH, EPSILON))
        .collect();
    let (baseline_loss, baseline_correct) = stats(&baseline, &trace.rows);
    let (target_loss, _) = stats(&target.margins, &trace.rows);
    if !selected.loss.is_finite()
        || (target_loss - selected.loss).abs() > 1e-10 * (1.0 + target_loss.abs())
    {
        return Err("reconstructed winner loss disagrees with ranking".into());
    }
    let target_norm = dot(&target.delta, &target.delta).sqrt();
    let sham_norm = dot(&sham.delta, &sham.delta).sqrt();
    let cosine = dot(&target.delta, &sham.delta) / (target_norm * sham_norm);
    let ratio = sham_norm / target_norm;
    let matched = (ratio - 1.0).abs() <= 0.01 && cosine.abs() <= 0.01;
    let mut out = BufWriter::new(io::stdout().lock());
    write!(
        out,
        "{{\"tensor\":\"{TENSOR}\",\"width\":{WIDTH},\"channels\":{CHANNELS},\"candidates\":{},",
        2 * CHANNELS * SWEEP.len()
    )?;
    write!(
        out,
        "\"token_ids\":{:?},\"dose_order\":{SWEEP:?},\"parent_column_bits\":{old:?},",
        trace.token_ids
    )?;
    write!(
        out,
        "\"selected\":{{\"direction\":{},\"channel\":{},\"alpha\":{:?},\"ranking_loss\":{:?}}},",
        selected.direction, selected.channel, SWEEP[selected.dose], selected.loss
    )?;
    write!(
        out,
        "\"baseline\":{{\"mean_loss\":{baseline_loss:?},\"correct\":{baseline_correct}}},"
    )?;
    write!(
        out,
        "\"realized_sham_to_target_norm_ratio\":{ratio:?},\"realized_cosine\":{cosine:?},\"matched_sham_passed\":{matched},"
    )?;
    write!(out, "\"target\":")?;
    emit_edit(&mut out, &target, &trace, old, &baseline)?;
    write!(out, ",\"sham\":")?;
    emit_edit(&mut out, &sham, &trace, old, &baseline)?;
    write!(out, ",\"rows\":[")?;
    for (i, row) in trace.rows.iter().enumerate() {
        if i != 0 {
            write!(out, ",")?;
        }
        write!(
            out,
            "{{\"pair\":{},\"target\":{},\"channel_activation\":{:?},\"baseline_margin\":{:?},\"capture_native_margin\":{:?},\"target_margin\":{:?},\"sham_margin\":{:?}}}",
            row.pair,
            row.target,
            row.activation[selected.channel],
            baseline[i],
            row.native_margin,
            target.margins[i],
            sham.margins[i]
        )?;
    }
    writeln!(out, "]}}")?;
    out.flush()?;
    Ok(())
}

fn sha256(path: &Path) -> Outcome<String> {
    let output = Command::new("sha256sum").arg("--").arg(path).output()?;
    if !output.status.success() {
        return Err("sha256sum failed".into());
    }
    Ok(std::str::from_utf8(&output.stdout)?
        .split_once(' ')
        .ok_or("invalid digest")?
        .0
        .to_owned())
}

fn patch(parent: &Path, variant: &Path, manifest: &Path) -> Outcome<()> {
    let target = variant.join("model.safetensors");
    let first = fs::metadata(parent)?;
    let second = fs::symlink_metadata(&target)?;
    if !variant.join("violet-parent.json").is_file()
        || !second.is_file()
        || first.len() != CHECKPOINT_SIZE
        || second.len() != first.len()
        || (first.dev(), first.ino()) == (second.dev(), second.ino())
        || sha256(parent)? != PARENT_SHA
        || sha256(&target)? != PARENT_SHA
    {
        return Err("expected untouched verified and independent registry fork".into());
    }
    let mut edit = BufReader::new(File::open(manifest)?);
    if &take::<8>(&mut edit)? != b"VWSPEDIT" {
        return Err("invalid column manifest".into());
    }
    let channel = read_u32(&mut edit)?;
    let old = read_words(&mut edit, WIDTH)?;
    let new = read_words(&mut edit, WIDTH)?;
    if channel >= CHANNELS || edit.read(&mut [0])? != 0 || old == new {
        return Err("invalid or empty BF16 column effect".into());
    }
    let temp = variant.join(".pending-wsp.safetensors");
    OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(&temp)?;
    let result: Outcome<()> = (|| {
        if !Command::new("cp")
            .args(["--reflink=auto", "--"])
            .arg(&target)
            .arg(&temp)
            .status()?
            .success()
        {
            return Err("copy of verified fork failed".into());
        }
        let mut candidate = OpenOptions::new().read(true).write(true).open(&temp)?;
        for (row, (&old, &new)) in old.iter().zip(&new).enumerate() {
            let offset = TENSOR_OFFSET + 2 * (row * CHANNELS + channel) as u64;
            candidate.seek(SeekFrom::Start(offset))?;
            let seen = u16::from_le_bytes(take(&mut candidate)?);
            if seen != old {
                return Err(format!("original BF16 word differs at coordinate {row}").into());
            }
            candidate.seek(SeekFrom::Start(offset))?;
            candidate.write_all(&new.to_le_bytes())?;
        }
        candidate.sync_all()?;

        // Scan both entire files before publishing. Every untouched byte
        // (safetensors header, other tensors, and this matrix) must agree.
        candidate.rewind()?;
        let mut candidate = BufReader::new(candidate);
        let mut source = BufReader::new(File::open(parent)?);
        let mut left = vec![0; 1 << 20];
        let mut right = vec![0; left.len()];
        let mut row = 0;
        let mut offset = 0;
        while offset < CHECKPOINT_SIZE {
            let size = (CHECKPOINT_SIZE - offset).min(left.len() as u64) as usize;
            source.read_exact(&mut left[..size])?;
            candidate.read_exact(&mut right[..size])?;
            while row < WIDTH {
                let word_offset = TENSOR_OFFSET + 2 * (row * CHANNELS + channel) as u64;
                if word_offset + 2 > offset + size as u64 {
                    break;
                }
                let index = (word_offset - offset) as usize;
                if left[index..index + 2] != old[row].to_le_bytes()
                    || right[index..index + 2] != new[row].to_le_bytes()
                {
                    return Err(format!("verified column bits differ at coordinate {row}").into());
                }
                left[index..index + 2].copy_from_slice(&new[row].to_le_bytes());
                row += 1;
            }
            if left[..size] != right[..size] {
                return Err(format!("undeclared bytes changed in file chunk at {offset}").into());
            }
            offset += size as u64;
        }
        if row != WIDTH
            || candidate.read(&mut [0])? != 0
            || source.read(&mut [0])? != 0
            || sha256(parent)? != PARENT_SHA
        {
            return Err("size, verified word count, or parent digest disagrees".into());
        }
        let digest = sha256(&temp)?;
        let manifest_digest = sha256(manifest)?;
        let change_count = old.iter().zip(&new).filter(|(a, b)| a != b).count();
        fs::rename(&temp, &target)?;
        File::open(variant)?.sync_all()?;
        println!(
            "{{\"tensor\":\"{TENSOR}\",\"channel\":{channel},\"changed_words\":{change_count},\"verified_words\":{row},\"untouched_bytes_verified\":{},\"parent_sha256\":\"{PARENT_SHA}\",\"sha256\":\"{digest}\",\"column_manifest_sha256\":\"{manifest_digest}\"}}",
            CHECKPOINT_SIZE - 2 * WIDTH as u64
        );
        Ok(())
    })();
    if result.is_err() && temp.exists() {
        fs::remove_file(temp)?;
    }
    result
}

fn main() -> Outcome<()> {
    let args: Vec<_> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("fit") if args.len() == 2 => fit(),
        Some("patch") if args.len() == 5 => patch(
            Path::new(&args[2]),
            Path::new(&args[3]),
            Path::new(&args[4]),
        ),
        _ => Err("usage: weight-space fit | weight-space patch PARENT VARIANT MANIFEST".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_ties_and_rounds_near_midpoint_without_fp32_double_rounding() {
        let midpoint = (decode(0x3f80) + decode(0x3f81)) / 2.0;
        assert_eq!(round_bf16(midpoint), 0x3f80);
        assert_eq!(round_bf16(midpoint + 1e-10), 0x3f81);
        assert_eq!(round_bf16(-midpoint - 1e-10), 0xbf81);
        assert_eq!(round_bf16((decode(0x3f81) + decode(0x3f82)) / 2.0), 0x3f82);
        assert_eq!(round_bf16(-0.0), 0x8000);
    }

    #[test]
    fn final_rms_changes_an_orthogonal_readout_and_respects_zero_activation() {
        let initial = rms_margin(1.0, 2.0, 2, 0.0);
        let change = rms_margin(1.0, 2.0 + 2.0 + 1.0, 2, 0.0);
        let silent = rms_margin(1.0, 2.0 + 0.0 * (2.0 + 1.0), 2, 0.0);
        assert_eq!(initial, 1.0);
        assert_eq!(silent, initial);
        assert!((change - 0.6324555320336759).abs() < 1e-15);
    }
}
