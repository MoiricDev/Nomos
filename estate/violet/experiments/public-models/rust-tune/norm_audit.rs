//! Rank direct interventions on one stored Qwen final RMSNorm scale.

use std::fmt::Write as _;
use std::io::{self, BufReader, Read};

const WIDTH: usize = 896;
const OPERATORS: [&str; 4] = ["+", "-", "==", "!="];

struct Case {
    pair: usize,
    target: usize,
    tokens: u32,
    truncated: bool,
    logits: [f64; 2],
    normalized: Vec<f64>,
}

impl Case {
    fn target_margin(&self) -> f64 {
        self.logits[self.target] - self.logits[1 - self.target]
    }

    fn correct(&self, margin: f64) -> bool {
        margin > 0.0 || (margin == 0.0 && self.target == 0)
    }
}

struct Trace {
    gamma: Vec<u16>,
    head: [Vec<u16>; 4],
    sham_keys: Vec<[u8; 32]>,
    cases: Vec<Case>,
    token_ids: [u32; 4],
}

impl Trace {
    fn margin_effect(&self, case: &Case, index: usize) -> f64 {
        let target = bf16(self.head[2 * case.pair + case.target][index]);
        let competing = bf16(self.head[2 * case.pair + 1 - case.target][index]);
        (-bf16(self.gamma[index]) * case.normalized[index]) * (target - competing)
    }
}

fn bytes<const N: usize>(input: &mut impl Read) -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    input.read_exact(&mut bytes)?;
    Ok(bytes)
}

fn read_u32(input: &mut impl Read) -> io::Result<u32> {
    Ok(u32::from_le_bytes(bytes(input)?))
}

fn read_f32(input: &mut impl Read) -> io::Result<f64> {
    let value = f32::from_le_bytes(bytes(input)?);
    if !value.is_finite() {
        return Err(io::Error::other("nonfinite model trace"));
    }
    Ok(f64::from(value))
}

fn bf16(raw: u16) -> f64 {
    f64::from(f32::from_bits(u32::from(raw) << 16))
}

fn read_bf16s(input: &mut impl Read) -> io::Result<Vec<u16>> {
    (0..WIDTH)
        .map(|_| {
            let raw = u16::from_le_bytes(bytes(input)?);
            if !bf16(raw).is_finite() {
                return Err(io::Error::other("nonfinite BF16 stored weight"));
            }
            Ok(raw)
        })
        .collect()
}

fn read_trace(input: &mut impl Read) -> io::Result<Trace> {
    if &bytes::<8>(input)? != b"VIOLET01" {
        return Err(io::Error::other("unexpected trace format"));
    }
    let count = read_u32(input)?;
    if !(1..=4096).contains(&count) || read_u32(input)? != WIDTH as u32 {
        return Err(io::Error::other("unexpected trace dimensions"));
    }
    let mut token_ids = [0; 4];
    for id in &mut token_ids {
        *id = read_u32(input)?;
    }
    let gamma = read_bf16s(input)?;
    let head = [read_bf16s(input)?, read_bf16s(input)?, read_bf16s(input)?, read_bf16s(input)?];
    let sham_keys = (0..WIDTH).map(|_| bytes(input)).collect::<io::Result<_>>()?;
    let mut cases = Vec::with_capacity(count as usize);
    for _ in 0..count {
        let pair = read_u32(input)? as usize;
        let target = read_u32(input)? as usize;
        let tokens = read_u32(input)?;
        let truncated = read_u32(input)?;
        if pair > 1 || target > 1 || !(1..=256).contains(&tokens) || truncated > 1 {
            return Err(io::Error::other("invalid trace case"));
        }
        cases.push(Case {
            pair,
            target,
            tokens,
            truncated: truncated == 1,
            logits: [read_f32(input)?, read_f32(input)?],
            normalized: (0..WIDTH).map(|_| read_f32(input)).collect::<io::Result<_>>()?,
        });
    }
    if input.read(&mut [0])? != 0 {
        return Err(io::Error::other("trailing trace data"));
    }
    Ok(Trace { gamma, head, sham_keys, cases, token_ids })
}

fn loss(margin: f64) -> f64 {
    if margin >= 0.0 {
        (-margin).exp().ln_1p()
    } else {
        -margin + margin.exp().ln_1p()
    }
}

struct Effect {
    row: usize,
    margin_change: f64,
    loss_gain: f64,
}

struct Coordinate {
    index: usize,
    effects: Vec<Effect>,
    gain: f64,
    mean_margin_change: f64,
    fixes: usize,
    breaks: usize,
}

fn analyze(trace: &Trace, index: usize) -> Coordinate {
    let mut gain = 0.0;
    let mut mean_margin_change = 0.0;
    let mut fixes = 0;
    let mut breaks = 0;
    let mut effects = Vec::with_capacity(trace.cases.len());
    for (row, case) in trace.cases.iter().enumerate() {
        let margin = case.target_margin();
        let change = trace.margin_effect(case, index);
        let loss_gain = loss(margin) - loss(margin + change);
        gain += loss_gain;
        mean_margin_change += change;
        match (case.correct(margin), case.correct(margin + change)) {
            (false, true) => fixes += 1,
            (true, false) => breaks += 1,
            _ => (),
        }
        effects.push(Effect { row, margin_change: change, loss_gain });
    }
    effects.sort_by(|a, b| a.loss_gain.total_cmp(&b.loss_gain).then(a.row.cmp(&b.row)));
    let n = trace.cases.len() as f64;
    Coordinate { index, effects, gain: gain / n, mean_margin_change: mean_margin_change / n, fixes, breaks }
}

fn json_witness(trace: &Trace, index: usize, example: &Effect) -> String {
    let case = &trace.cases[example.row];
    let activation = case.normalized[index];
    let target_index = 2 * case.pair + case.target;
    let competing_index = 2 * case.pair + 1 - case.target;
    let target = bf16(trace.head[target_index][index]);
    let competing = bf16(trace.head[competing_index][index]);
    let gamma = bf16(trace.gamma[index]);
    format!(
        concat!("{{\"train_row\":{},\"target\":\"{}\",\"competing\":\"{}\",\"tokens\":{},\"truncated\":{},",
                "\"normalized_activation\":{},\"gamma_times_activation\":{},\"output_weight_difference\":{},",
                "\"target_logit\":{},\"competing_logit\":{},\"target_margin\":{},",
                "\"predicted_target_logit_change\":{},\"predicted_competing_logit_change\":{},",
                "\"predicted_target_margin_change\":{},\"predicted_loss_gain\":{}}}"),
        example.row, OPERATORS[target_index], OPERATORS[competing_index], case.tokens, case.truncated,
        activation, gamma * activation, target - competing, case.logits[case.target],
        case.logits[1 - case.target], case.target_margin(), -gamma * activation * target,
        -gamma * activation * competing, example.margin_change, example.loss_gain,
    )
}

fn hex(bytes: &[u8]) -> String {
    let mut encoded = String::with_capacity(2 * bytes.len());
    for byte in bytes {
        write!(encoded, "{byte:02x}").expect("write to string");
    }
    encoded
}

fn json_coordinate(trace: &Trace, stat: &Coordinate) -> String {
    let index = stat.index;
    let raw = trace.gamma[index];
    let output_weights = OPERATORS
        .iter()
        .zip(&trace.head)
        .map(|(name, row)| {
            let value = row[index];
            format!("\"{name}\":{{\"value\":{},\"bf16_hex\":\"0x{value:04x}\"}}", bf16(value))
        })
        .collect::<Vec<_>>()
        .join(",");
    let first = &stat.effects[0];
    let last = stat.effects.last().expect("nonempty effects");
    let middle = &stat.effects[stat.effects.len() / 2];
    format!(
        concat!("{{\"index\":{index},\"gamma\":{},\"gamma_bf16_hex\":\"0x{raw:04x}\",",
                "\"output_weights\":{{{output_weights}}},\"mean_predicted_log_loss_gain\":{},",
                "\"mean_predicted_target_margin_change\":{},\"predicted_fixes\":{},\"predicted_breaks\":{},",
                "\"examples\":{{\"largest_gain\":{},\"largest_loss\":{},\"median_by_gain\":{}}}}}"),
        bf16(raw), stat.gain, stat.mean_margin_change, stat.fixes, stat.breaks,
        json_witness(trace, index, last), json_witness(trace, index, first), json_witness(trace, index, middle),
        index = index, raw = raw, output_weights = output_weights,
    )
}

fn main() -> io::Result<()> {
    let trace = read_trace(&mut BufReader::new(io::stdin().lock()))?;
    let mut ranked: Vec<_> = (0..WIDTH)
        .filter(|&index| bf16(trace.gamma[index]) != 0.0)
        .map(|index| analyze(&trace, index))
        .collect();
    if ranked.len() < 9 {
        return Err(io::Error::other("insufficient nonzero coordinates"));
    }
    ranked.sort_by(|a, b| b.gain.total_cmp(&a.gain).then(a.index.cmp(&b.index)));
    let baseline_correct = trace.cases.iter().filter(|case| case.correct(case.target_margin())).count();
    let baseline_loss = trace.cases.iter().map(|case| loss(case.target_margin())).sum::<f64>()
        / trace.cases.len() as f64;
    let truncated = trace.cases.iter().filter(|case| case.truncated).count();
    let max_tokens = trace.cases.iter().map(|case| case.tokens).max().expect("nonempty cases");
    let first_family = trace.cases.iter().filter(|case| case.pair == 0).count();
    let shortlist: Vec<_> = ranked[..8].iter().map(|candidate| candidate.index).collect();
    let chosen = shortlist[0];
    let distance = |index| (bf16(trace.gamma[index]).abs() - bf16(trace.gamma[chosen]).abs()).abs();
    let sham = ranked[8..].iter().map(|candidate| candidate.index).min_by(|&a, &b| {
        distance(a).total_cmp(&distance(b))
            .then(trace.sham_keys[a].cmp(&trace.sham_keys[b]))
            .then(a.cmp(&b))
    }).expect("at least one nonzero coordinate beyond shortlist");
    let examples: Vec<_> = ranked[..8].iter().map(|stat| json_coordinate(&trace, stat)).collect();
    let sham_stat = ranked.iter().find(|stat| stat.index == sham).expect("sham was analyzed");
    println!(
        concat!("{{\"training_count\":{},\"train_pair_counts\":{{\"+,-\":{},\"==,!=\":{}}},",
                "\"baseline_correct\":{baseline_correct},\"baseline_mean_binary_log_loss\":{baseline_loss},",
                "\"truncated\":{truncated},\"max_tokens\":{max_tokens},\"operators\":[\"+\",\"-\",\"==\",\"!=\"],",
                "\"operator_token_ids\":{:?},\"target_tensor\":\"model.norm.weight\",",
                "\"tuned_new_bf16_hex\":\"0x0000\",\"shortlist\":[{}],\"sham\":{},\"sham_key_sha256\":\"{}\",",
                "\"sham_absolute_magnitude_distance\":{}}}"),
        trace.cases.len(), first_family, trace.cases.len() - first_family, trace.token_ids,
        examples.join(","), json_coordinate(&trace, sham_stat), hex(&trace.sham_keys[sham]), distance(sham),
        baseline_correct = baseline_correct, baseline_loss = baseline_loss, truncated = truncated,
        max_tokens = max_tokens,
    );
    Ok(())
}
