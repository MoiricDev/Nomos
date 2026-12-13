//! Fixed-capacity pose readouts over observed and forecast PushT features.

use std::collections::BTreeMap;
use std::env;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};

mod goal_rank;

const W: usize = 192;
const K: usize = W + 6;
const BRANCHES: usize = 4;
const POSE: usize = 4;
const PENALTY: f64 = 0.1;
const BLOCK_WIDTH: f64 = 120.0;
const CENTROID_Y: f64 = 285.0 / 7.0;
const GRID: usize = 112;

fn bad(detail: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, detail)
}

fn numbers<'a>(cells: impl Iterator<Item = &'a str>, size: usize) -> io::Result<Vec<f64>> {
    let values = cells.collect::<Vec<_>>();
    if values.len() != size {
        return Err(bad("unexpected numeric row shape"));
    }
    values
        .into_iter()
        .map(|cell| {
            cell.parse::<f64>()
                .ok()
                .filter(|value| value.is_finite())
                .ok_or_else(|| bad("nonfinite or invalid number"))
        })
        .collect()
}

fn keyed<T>(path: &str, parse: impl Fn(&str) -> io::Result<T>) -> io::Result<BTreeMap<String, T>> {
    let mut data = BTreeMap::new();
    for line in fs::read_to_string(path)?.lines() {
        let (id, rest) = line
            .split_once('\t')
            .ok_or_else(|| bad("missing scene columns"))?;
        if id.is_empty()
            || id.chars().any(char::is_whitespace)
            || data.insert(id.to_owned(), parse(rest)?).is_some()
        {
            return Err(bad("invalid or repeated ID"));
        }
    }
    if data.is_empty() {
        return Err(bad("empty projection"));
    }
    Ok(data)
}

struct Scene {
    geometry: Vec<f64>,
    goal: Vec<u8>,
}

impl Scene {
    fn parse(row: &str) -> io::Result<Self> {
        let (geometry, mask) = row
            .rsplit_once('\t')
            .ok_or_else(|| bad("missing goal silhouette"))?;
        let geometry = numbers(geometry.split('\t'), 6 + 4 * BRANCHES)?;
        if !mask.is_ascii() || mask.len() != GRID * GRID / 4 {
            return Err(bad("invalid goal silhouette length"));
        }
        let goal = (0..mask.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&mask[i..i + 2], 16).map_err(|_| bad("invalid mask byte")))
            .collect::<io::Result<Vec<_>>>()?;
        let rotation_norm = geometry[2].powi(2) + geometry[3].powi(2);
        if goal.iter().all(|&x| x == 0) || (rotation_norm - 1.0).abs() > 1e-6 {
            return Err(bad("empty goal or malformed start orientation"));
        }
        Ok(Self { geometry, goal })
    }

    fn predictors(&self, forecast: &[f64], branch: usize, dynamics: bool) -> Vec<f64> {
        let begin = 6 + 4 * branch;
        let mut features = self.geometry[4..6].to_vec();
        features.extend_from_slice(&self.geometry[begin..begin + 4]);
        let start = &forecast[BRANCHES * W..(BRANCHES + 1) * W];
        if dynamics {
            features.extend(
                forecast[branch * W..(branch + 1) * W]
                    .iter()
                    .zip(start)
                    .map(|(end, start)| end - start),
            );
        } else {
            features.extend_from_slice(start);
        }
        features
    }

    fn target(&self, actual: &[f64]) -> [f64; POSE] {
        let (cx, cy, cos, sin) = (
            self.geometry[0],
            self.geometry[1],
            self.geometry[2],
            self.geometry[3],
        );
        let dx = (actual[0] - cx) / BLOCK_WIDTH;
        let dy = (actual[1] - cy) / BLOCK_WIDTH;
        let (sy, cyaw) = actual[2].sin_cos();
        [
            cos * dx + sin * dy,
            -sin * dx + cos * dy,
            cos * sy - sin * cyaw,
            cos * cyaw + sin * sy - 1.0,
        ]
    }

    fn world_pose(&self, delta: [f64; POSE]) -> [f64; 3] {
        let (cx, cy, cos, sin) = (
            self.geometry[0],
            self.geometry[1],
            self.geometry[2],
            self.geometry[3],
        );
        let rotation = if delta[2] == 0.0 && delta[3] == -1.0 {
            0.0
        } else {
            delta[2].atan2(1.0 + delta[3])
        };
        [
            cx + BLOCK_WIDTH * (cos * delta[0] - sin * delta[1]),
            cy + BLOCK_WIDTH * (sin * delta[0] + cos * delta[1]),
            sin.atan2(cos) + rotation,
        ]
    }

    fn goal_overlap(&self, pose: [f64; 3]) -> f64 {
        let [cx, cy, angle] = pose;
        let (sin, cos) = angle.sin_cos();
        let (mut intersection, mut union) = (0, 0);
        for i in 0..GRID * GRID {
            // Geometry projection samples at the second pixel of each 2×2 cell.
            let dx = ((i % GRID) as f64 + 0.75) * 512.0 / GRID as f64 - cx;
            let dy = ((i / GRID) as f64 + 0.75) * 512.0 / GRID as f64 - cy;
            let x = (cos * dx + sin * dy).abs();
            let y = -sin * dx + cos * dy + CENTROID_Y;
            let predicts = (x <= 60.0 && (0.0..=30.0).contains(&y))
                || (x <= 15.0 && (30.0..=120.0).contains(&y));
            let target = self.goal[i / 8] & (1 << (7 - i % 8)) != 0;
            intersection += u32::from(predicts && target);
            union += u32::from(predicts || target);
        }
        f64::from(intersection) / f64::from(union)
    }
}

struct Ridge {
    means: Vec<f64>,
    inverse_std: Vec<f64>,
    intercept: [f64; POSE],
    weights: Vec<[f64; POSE]>,
}

fn solve<const OUTPUTS: usize>(
    mut covariance: Vec<Vec<f64>>,
    rhs: &mut [[f64; OUTPUTS]],
) -> io::Result<()> {
    let size = rhs.len();
    for row in 0..size {
        for col in 0..=row {
            let product: f64 = (0..col)
                .map(|k| covariance[row][k] * covariance[col][k])
                .sum();
            let residual = covariance[row][col] - product;
            covariance[row][col] = if row == col {
                if residual <= 0.0 || !residual.is_finite() {
                    return Err(bad("ridge covariance is not positive definite"));
                }
                residual.sqrt()
            } else {
                residual / covariance[col][col]
            };
        }
    }
    for out in 0..OUTPUTS {
        for row in 0..size {
            let product: f64 = (0..row).map(|i| covariance[row][i] * rhs[i][out]).sum();
            rhs[row][out] = (rhs[row][out] - product) / covariance[row][row];
        }
        for row in (0..size).rev() {
            let product: f64 = (row + 1..size)
                .map(|i| covariance[i][row] * rhs[i][out])
                .sum();
            rhs[row][out] = (rhs[row][out] - product) / covariance[row][row];
        }
    }
    Ok(())
}

impl Ridge {
    fn fit(examples: &[(Vec<f64>, [f64; POSE])]) -> io::Result<Self> {
        let n = examples.len() as f64;
        let means: Vec<_> = (0..K)
            .map(|j| examples.iter().map(|x| x.0[j]).sum::<f64>() / n)
            .collect();
        let inverse_std: Vec<_> = (0..K)
            .map(|j| {
                let variance = examples
                    .iter()
                    .map(|x| (x.0[j] - means[j]).powi(2))
                    .sum::<f64>()
                    / n;
                if variance <= 1e-12 {
                    0.0
                } else {
                    variance.sqrt().recip()
                }
            })
            .collect();
        let intercept: [f64; POSE] =
            std::array::from_fn(|p| examples.iter().map(|x| x.1[p]).sum::<f64>() / n);
        let mut covariance = vec![vec![0.0; K]; K];
        let mut weights = vec![[0.0; POSE]; K];
        for (features, targets) in examples {
            let x: Vec<_> = (0..K)
                .map(|j| (features[j] - means[j]) * inverse_std[j])
                .collect();
            for j in 0..K {
                for k in 0..=j {
                    covariance[j][k] += x[j] * x[k];
                }
                for p in 0..POSE {
                    weights[j][p] += x[j] * (targets[p] - intercept[p]);
                }
            }
        }
        for (j, row) in covariance.iter_mut().enumerate() {
            row[j] += n * PENALTY;
        }
        solve(covariance, &mut weights)?;
        Ok(Self {
            means,
            inverse_std,
            intercept,
            weights,
        })
    }

    fn estimate(&self, features: &[f64]) -> [f64; POSE] {
        let mut y = self.intercept;
        for (j, &x) in features.iter().enumerate() {
            let value = (x - self.means[j]) * self.inverse_std[j];
            for (out, weight) in y.iter_mut().zip(self.weights[j]) {
                *out += value * weight;
            }
        }
        y
    }

    fn values(&self) -> impl Iterator<Item = f64> + '_ {
        self.means
            .iter()
            .copied()
            .chain(self.inverse_std.iter().copied())
            .chain(self.intercept)
            .chain(self.weights.iter().flatten().copied())
    }

    fn parse(line: &str) -> io::Result<Self> {
        let v = numbers(line.split('\t'), 2 * K + POSE + K * POSE)?;
        let offset = 2 * K + POSE;
        Ok(Self {
            means: v[..K].to_vec(),
            inverse_std: v[K..2 * K].to_vec(),
            intercept: v[2 * K..offset].try_into().unwrap(),
            weights: v[offset..]
                .chunks_exact(POSE)
                .map(|v| v.try_into().unwrap())
                .collect(),
        })
    }
}

fn write_line(out: &mut fs::File, values: impl IntoIterator<Item = f64>) -> io::Result<()> {
    let cells: Vec<_> = values.into_iter().map(|x| x.to_string()).collect();
    writeln!(out, "{}", cells.join("\t"))
}

fn main() -> io::Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    if args.first().is_some_and(|mode| mode == "geometry-predict") {
        return goal_rank::geometry_predict(&args);
    }
    if matches!(
        args.first().map(String::as_str),
        Some("rank-fit" | "rank-predict")
    ) {
        return goal_rank::run(&args);
    }
    if args.len() != 5 {
        return Err(bad(
            "expected fit|predict, scene TSV, forecast TSV, labels or models TSV, new output",
        ));
    }
    let scenes = keyed(&args[1], Scene::parse)?;
    let forecasts = keyed(&args[2], |row| {
        numbers(row.split('\t'), (BRANCHES + 1) * W + BRANCHES)
    })?;
    if !scenes.keys().eq(forecasts.keys()) {
        return Err(bad("scene and forecast IDs differ"));
    }
    match args[0].as_str() {
        "fit" => {
            let labels = keyed(&args[3], |row| numbers(row.split('\t'), 3 * BRANCHES))?;
            if !scenes.keys().eq(labels.keys()) {
                return Err(bad("scene and development label IDs differ"));
            }
            let mut out = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&args[4])?;
            for dynamics in [true, false] {
                let mut examples = Vec::with_capacity(scenes.len() * BRANCHES);
                for (id, scene) in &scenes {
                    for b in 0..BRANCHES {
                        examples.push((
                            scene.predictors(&forecasts[id], b, dynamics),
                            scene.target(&labels[id][3 * b..3 * (b + 1)]),
                        ));
                    }
                }
                write_line(&mut out, Ridge::fit(&examples)?.values())?;
            }
        }
        "predict" => {
            let models = fs::read_to_string(&args[3])?
                .lines()
                .map(Ridge::parse)
                .collect::<io::Result<Vec<_>>>()?;
            if models.len() != 2 {
                return Err(bad("expected two matched frozen models"));
            }
            let mut out = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&args[4])?;
            for (id, scene) in &scenes {
                write!(out, "{id}\t")?;
                let mut candidates = Vec::with_capacity(2 * BRANCHES * 4);
                for (dynamics, model) in [true, false].into_iter().zip(&models) {
                    for b in 0..BRANCHES {
                        let pose = scene.world_pose(model.estimate(&scene.predictors(
                            &forecasts[id],
                            b,
                            dynamics,
                        )));
                        candidates.extend([scene.goal_overlap(pose), pose[0], pose[1], pose[2]]);
                    }
                }
                if candidates.iter().any(|x| !x.is_finite()) {
                    return Err(bad("nonfinite ranked pose"));
                }
                write_line(&mut out, candidates)?;
            }
        }
        _ => return Err(bad("expected fit or predict")),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cholesky_solves_correlated_two_feature_system() {
        let mut rhs = [[9.0; POSE], [8.0; POSE]];
        solve(vec![vec![4.0, 1.0], vec![1.0, 3.0]], &mut rhs).unwrap();
        for y in rhs[0] {
            assert!((y - 19.0 / 11.0).abs() < 1e-14);
        }
        for y in rhs[1] {
            assert!((y - 23.0 / 11.0).abs() < 1e-14);
        }
    }

    #[test]
    fn pose_target_reconstructs_the_original_rigid_pose() {
        let (s, c) = 0.9_f64.sin_cos();
        let scene = Scene {
            geometry: vec![130.0, 250.0, c, s],
            goal: vec![],
        };
        let actual = [140.0, 270.0, 1.1];
        for (estimate, reference) in scene.world_pose(scene.target(&actual)).iter().zip(actual) {
            assert!((estimate - reference).abs() < 1e-12);
        }
    }
}
