//! Calibrate pixel geometry with equal within-start branch-pair supervision.

use super::{BLOCK_WIDTH, BRANCHES, GRID, Scene, W, bad, keyed, numbers, solve, write_line};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};

const PROJECTED: usize = 16;
const GROUP: usize = W / PROJECTED;
const COMMON: usize = 12;
const PENALTY: f64 = 0.1;

#[derive(Clone, Copy)]
enum Inputs {
    Geometry,
    Current,
    Forecast,
}

const ARMS: [Inputs; 3] = [Inputs::Geometry, Inputs::Current, Inputs::Forecast];

impl Inputs {
    fn width(self) -> usize {
        match self {
            Self::Geometry => COMMON,
            Self::Current | Self::Forecast => COMMON + PROJECTED * 4,
        }
    }
}

struct Projection {
    order: [usize; W],
    signs: [f64; W],
}

impl Projection {
    fn new() -> Self {
        let mut state = 30543_u64;
        let mut next = || {
            state = state.wrapping_add(0x9e3779b97f4a7c15);
            let z = (state ^ (state >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
            let z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
            z ^ (z >> 31)
        };
        let mut order = std::array::from_fn(|i| i);
        for i in (1..W).rev() {
            order.swap(i, (next() % (i as u64 + 1)) as usize);
        }
        let signs = std::array::from_fn(|_| if next() & 1 == 0 { 1.0 } else { -1.0 });
        Self { order, signs }
    }

    fn apply(&self, embedding: &[f64]) -> [f64; PROJECTED] {
        std::array::from_fn(|row| {
            let indices = row * GROUP..(row + 1) * GROUP;
            indices
                .map(|i| self.signs[i] * embedding[self.order[i]])
                .sum::<f64>()
                / (GROUP as f64).sqrt()
        })
    }
}

fn local_goal(scene: &Scene) -> [f64; 2] {
    let (mut area, mut x, mut y) = (0.0, 0.0, 0.0);
    for i in 0..GRID * GRID {
        if scene.goal[i / 8] & (1 << (7 - i % 8)) != 0 {
            area += 1.0;
            x += (i % GRID) as f64 + 0.75;
            y += (i / GRID) as f64 + 0.75;
        }
    }
    let scale = 512.0 / (GRID as f64 * area);
    let dx = (x * scale - scene.geometry[0]) / BLOCK_WIDTH;
    let dy = (y * scale - scene.geometry[1]) / BLOCK_WIDTH;
    let (c, s) = (scene.geometry[2], scene.geometry[3]);
    [c * dx + s * dy, -s * dx + c * dy]
}

fn geometry_branches(scene: &Scene, pixel: &[f64]) -> [Vec<f64>; BRANCHES] {
    let [gx, gy] = local_goal(scene);
    let (px, py) = (scene.geometry[4], scene.geometry[5]);
    std::array::from_fn(|i| {
        let h = pixel[i];
        let q = &scene.geometry[6 + 4 * i..10 + 4 * i];
        let (dx, dy) = (q[0] + q[2], q[1] + q[3]);
        let (ox, oy) = (q[0] - q[2], q[1] - q[3]);
        vec![
            h,
            h * h,
            q[0],
            q[1],
            q[2],
            q[3],
            dx * gx + dy * gy,
            dx * gy - dy * gx,
            ox * gx + oy * gy,
            ox * gy - oy * gx,
            dx * px + dy * py,
            dx * py - dy * px,
        ]
    })
}

fn branches(
    scene: &Scene,
    forecast: &[f64],
    pixel: &[f64],
    arm: Inputs,
    projection: &Projection,
) -> [Vec<f64>; BRANCHES] {
    let mut derived = geometry_branches(scene, pixel);
    for (i, features) in derived.iter_mut().enumerate() {
        let projected = match arm {
            Inputs::Geometry => break,
            Inputs::Current => projection.apply(&forecast[BRANCHES * W..(BRANCHES + 1) * W]),
            Inputs::Forecast => projection.apply(&forecast[i * W..(i + 1) * W]),
        };
        let q = &scene.geometry[6 + 4 * i..10 + 4 * i];
        for z in projected {
            features.extend(q.iter().map(|a| z * a));
        }
    }
    derived
}

fn utility(geometry_score: f64, features: &[f64], weights: &[f64]) -> f64 {
    geometry_score
        + features
            .iter()
            .zip(weights)
            .map(|(x, w)| x * w)
            .sum::<f64>()
}

fn pixel_scores(row: &str, width: usize) -> io::Result<Vec<f64>> {
    let scores = numbers(row.split('\t'), width)?;
    if scores.iter().any(|x| !(0.0..=1.0).contains(x)) {
        return Err(bad("invalid benchmark overlap"));
    }
    Ok(scores)
}

pub(super) fn geometry_predict(args: &[String]) -> io::Result<()> {
    if args.len() != 5 {
        return Err(bad(
            "expected geometry-predict scene TSV, pixel TSV, model TSV, new output",
        ));
    }
    let scenes = keyed(&args[1], Scene::parse)?;
    let pixel = keyed(&args[2], |row| pixel_scores(row, BRANCHES))?;
    if !scenes.keys().eq(pixel.keys()) {
        return Err(bad("scene and pixel IDs differ"));
    }
    let model = fs::read_to_string(&args[3])?;
    let weights = numbers(model.trim_end_matches('\n').split('\t'), COMMON)?;
    let mut out = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&args[4])?;
    for (id, scene) in &scenes {
        let raw = &pixel[id];
        let branches = geometry_branches(scene, raw);
        let scores: [f64; BRANCHES] =
            std::array::from_fn(|i| utility(raw[i], &branches[i], &weights));
        if scores.iter().any(|score| !score.is_finite()) {
            return Err(bad("nonfinite calibrated utility"));
        }
        write!(out, "{id}\t")?;
        write_line(&mut out, scores)?;
    }
    Ok(())
}

fn pair_difference(left: &[f64], right: &[f64]) -> Vec<f64> {
    left.iter().zip(right).map(|(a, b)| a - b).collect()
}

fn fit(pairs: &[(Vec<f64>, f64)], width: usize) -> io::Result<Vec<f64>> {
    let n = pairs.len() as f64;
    let scales: Vec<_> = (0..width)
        .map(|j| {
            let variance = pairs.iter().map(|x| x.0[j].powi(2)).sum::<f64>() / n;
            if variance <= 1e-12 {
                0.0
            } else {
                variance.sqrt().recip()
            }
        })
        .collect();
    let mut cov = vec![vec![0.0; width]; width];
    let mut rhs = vec![[0.0]; width];
    for (x, y) in pairs {
        let scaled: Vec<_> = x.iter().zip(&scales).map(|(x, s)| x * s).collect();
        for j in 0..width {
            rhs[j][0] += scaled[j] * y;
            for k in 0..=j {
                cov[j][k] += scaled[j] * scaled[k];
            }
        }
    }
    for (i, row) in cov.iter_mut().enumerate() {
        row[i] += n * PENALTY;
    }
    solve(cov, &mut rhs)?;
    Ok(rhs.into_iter().zip(scales).map(|([w], s)| w * s).collect())
}

pub(super) fn run(args: &[String]) -> io::Result<()> {
    let training = match args[0].as_str() {
        "rank-fit" if args.len() == 5 => true,
        "rank-predict" if args.len() == 6 => false,
        _ => {
            return Err(bad(
                "expected rank-fit scene forecast fit new-output, or rank-predict scene forecast pixel model new-output",
            ));
        }
    };
    let scenes = keyed(&args[1], Scene::parse)?;
    let forecasts = keyed(&args[2], |r| {
        numbers(r.split('\t'), (BRANCHES + 1) * W + BRANCHES)
    })?;
    let pixel = keyed(&args[3], |r| {
        pixel_scores(r, if training { 2 * BRANCHES } else { BRANCHES })
    })?;
    if !scenes.keys().eq(forecasts.keys()) || !scenes.keys().eq(pixel.keys()) {
        return Err(bad("scene, forecast, and pixel IDs differ"));
    }
    let projection = Projection::new();
    let mut out = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(args.last().unwrap())?;
    if training {
        for arm in ARMS {
            let mut pairs = Vec::with_capacity(6 * scenes.len());
            for (id, scene) in &scenes {
                let scores = &pixel[id];
                let features = branches(scene, &forecasts[id], scores, arm, &projection);
                for i in 0..BRANCHES {
                    for j in i + 1..BRANCHES {
                        let label =
                            (scores[i + BRANCHES] - scores[j + BRANCHES]) - (scores[i] - scores[j]);
                        pairs.push((pair_difference(&features[i], &features[j]), label));
                    }
                }
            }
            write_line(&mut out, fit(&pairs, arm.width())?)?;
        }
    } else {
        let content = fs::read_to_string(&args[4])?;
        let lines: Vec<_> = content.lines().collect();
        if lines.len() != ARMS.len() {
            return Err(bad("expected three frozen rank readouts"));
        }
        let models = ARMS
            .iter()
            .zip(lines)
            .map(|(a, line)| numbers(line.split('\t'), a.width()))
            .collect::<io::Result<Vec<_>>>()?;
        for (id, scene) in &scenes {
            let scores = &pixel[id];
            let mut output = Vec::with_capacity(ARMS.len() * BRANCHES);
            for (arm, beta) in ARMS.into_iter().zip(&models) {
                for (x, h) in branches(scene, &forecasts[id], scores, arm, &projection)
                    .iter()
                    .zip(scores)
                {
                    output.push(utility(*h, x, beta));
                }
            }
            if output.iter().any(|s| !s.is_finite()) {
                return Err(bad("nonfinite predicted utility"));
            }
            write!(out, "{id}\t")?;
            write_line(&mut out, output)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reversal_and_cycle_follow_from_one_utility_per_branch() {
        let values = [[1.0, 2.0], [2.0, 5.0], [4.0, 3.0]];
        let ab = pair_difference(&values[0], &values[1]);
        let ba = pair_difference(&values[1], &values[0]);
        let bc = pair_difference(&values[1], &values[2]);
        let ca = pair_difference(&values[2], &values[0]);
        for i in 0..2 {
            assert_eq!(ab[i], -ba[i]);
            assert_eq!(ab[i] + bc[i] + ca[i], 0.0);
        }
    }

    #[test]
    fn shared_current_embedding_keeps_ordered_action_signal() {
        let mut scene = Scene {
            geometry: vec![0.0; 22],
            goal: vec![0; GRID * GRID / 8],
        };
        scene.goal[0] = 1;
        scene.geometry[2] = 1.0;
        scene.geometry[10..18].copy_from_slice(&[1.0, 0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0]);
        let mut z = vec![1.0; 5 * W];
        let p = Projection::new();
        // Activate one known projected coordinate with the same embedding at all steps.
        for embedding in z.chunks_exact_mut(W) {
            embedding.fill(0.0);
            embedding[p.order[0]] = 1.0;
        }
        let current = branches(&scene, &z, &[0.0; 4], Inputs::Current, &p);
        let forecast = branches(&scene, &z, &[0.0; 4], Inputs::Forecast, &p);
        assert_eq!(current, forecast);
        assert_ne!(current[1][COMMON..], current[2][COMMON..]);
        assert_eq!(
            fit(
                &[(pair_difference(&current[1], &current[2]), 0.0)],
                Inputs::Current.width()
            )
            .unwrap(),
            vec![0.0; Inputs::Current.width()]
        );
    }
}
