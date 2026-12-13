use serde::{Deserialize, Serialize};
use std::io::{self, BufRead, Write};

const MIN: [i32; 10] = [0, -3, -20, -3, -3, -4, -1, -5, 0, 0];
const MAX: [i32; 10] = [3, 3, 20, 3, 3, 4, 1, 5, 1, 1];
const BLOCKS: [&[usize]; 5] = [&[2], &[0, 1, 8], &[3, 4], &[5, 9], &[6, 7]];
const SEEDS: [u64; 3] = [11, 23, 47];
const WIDTHS: [usize; 2] = [2, 3];
const ITERATIONS: usize = 12;

type Ast = [i32; 10];
type Point = [f64; 3];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    id: String,
    v: Ast,
}

#[derive(Serialize, Deserialize)]
struct Tables {
    coarse: Vec<Point>,
    fine: Vec<Point>,
}

#[derive(Serialize, Deserialize)]
struct Run {
    seed: u64,
    width: usize,
    greedy: Vec<Tables>,
    fitted_joint: Vec<Tables>,
}

#[derive(Serialize)]
struct Prediction<'a> {
    split: &'a str,
    id: &'a str,
    arm: &'a str,
    bits: usize,
    seed: u64,
    code: Vec<usize>,
    decoded: Ast,
}

fn add(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] + b[i])
}

fn sub(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] - b[i])
}

fn error(a: Point, b: Point) -> f64 {
    sub(a, b).into_iter().map(|x| x * x).sum()
}

fn closest(row: Point, centers: &[Point]) -> usize {
    centers
        .iter()
        .enumerate()
        .min_by(|(_, left), (_, right)| error(row, **left).total_cmp(&error(row, **right)))
        .unwrap()
        .0
}

fn update(centers: &mut [Point], rows: impl IntoIterator<Item = (usize, Point)>) {
    let mut counts = vec![0; centers.len()];
    let mut sums = vec![[0.0; 3]; centers.len()];
    for (index, point) in rows {
        counts[index] += 1;
        sums[index] = add(sums[index], point);
    }
    for ((center, sum), count) in centers.iter_mut().zip(sums).zip(counts) {
        if count > 0 {
            *center = sum.map(|value| value / f64::from(count));
        }
    }
}

fn kmeans(rows: &[Point], len: usize, start: usize) -> Vec<Point> {
    let mut centers = vec![rows[start % rows.len()]];
    while centers.len() < len {
        let distance = |point: Point| error(point, centers[closest(point, &centers)]);
        let farthest = rows
            .iter()
            .max_by(|left, right| distance(**left).total_cmp(&distance(**right)))
            .unwrap();
        centers.push(*farthest);
    }
    for _ in 0..ITERATIONS {
        let assigned: Vec<_> = rows.iter().map(|&p| (closest(p, &centers), p)).collect();
        update(&mut centers, assigned);
    }
    centers
}

impl Tables {
    fn residual(rows: &[Point], len: usize, start: usize) -> Self {
        let coarse = kmeans(rows, len, start);
        let residual: Vec<_> = rows
            .iter()
            .map(|&point| sub(point, coarse[closest(point, &coarse)]))
            .collect();
        let fine = kmeans(&residual, len, start);
        Self { coarse, fine }
    }

    fn greedy(&self, point: Point) -> [usize; 2] {
        let a = closest(point, &self.coarse);
        [a, closest(sub(point, self.coarse[a]), &self.fine)]
    }

    fn joint(&self, point: Point) -> [usize; 2] {
        let mut best = f64::INFINITY;
        let mut result = [0, 0];
        for (a, &left) in self.coarse.iter().enumerate() {
            for (b, &right) in self.fine.iter().enumerate() {
                let cost = error(point, add(left, right));
                if cost < best {
                    best = cost;
                    result = [a, b];
                }
            }
        }
        result
    }

    fn decode(&self, [a, b]: [usize; 2]) -> Point {
        add(self.coarse[a], self.fine[b])
    }

    fn joint_fit(&self, rows: &[Point]) -> Self {
        let mut tables = Self {
            coarse: self.coarse.clone(),
            fine: self.fine.clone(),
        };
        for _ in 0..ITERATIONS {
            let assigned: Vec<_> = rows.iter().map(|&point| tables.joint(point)).collect();
            update(
                &mut tables.coarse,
                assigned
                    .iter()
                    .zip(rows)
                    .map(|(&[a, b], &p)| (a, sub(p, tables.fine[b]))),
            );
            update(
                &mut tables.fine,
                assigned
                    .iter()
                    .zip(rows)
                    .map(|(&[a, b], &p)| (b, sub(p, tables.coarse[a]))),
            );
        }
        tables
    }
}

fn normalize(ast: Ast, block: &[usize]) -> Point {
    let mut point = [0.0; 3];
    for (coordinate, &i) in point.iter_mut().zip(block) {
        *coordinate = f64::from(ast[i] - MIN[i]) / f64::from(MAX[i] - MIN[i]);
    }
    point
}

fn denormalize(point: Point, block: &[usize], ast: &mut Ast) {
    for (x, &i) in point.into_iter().zip(block) {
        let offset = x * f64::from(MAX[i] - MIN[i]);
        ast[i] = (MIN[i] + offset.round() as i32).clamp(MIN[i], MAX[i]);
    }
}

fn fit(rows: &[Input]) -> Vec<Run> {
    let blocks = BLOCKS.map(|block| {
        rows.iter()
            .map(|row| normalize(row.v, block))
            .collect::<Vec<_>>()
    });
    let mut runs = Vec::new();
    for seed in SEEDS {
        for width in WIDTHS {
            let mut greedy = Vec::new();
            let mut fitted_joint = Vec::new();
            for (i, block) in blocks.iter().enumerate() {
                let tables = Tables::residual(block, 1 << width, seed as usize + i * 101);
                fitted_joint.push(tables.joint_fit(block));
                greedy.push(tables);
            }
            runs.push(Run {
                seed,
                width,
                greedy,
                fitted_joint,
            });
        }
    }
    runs
}

fn pack(ast: Ast) -> usize {
    (0..ast.len()).fold(0, |acc, i| {
        acc * (MAX[i] - MIN[i] + 1) as usize + (ast[i] - MIN[i]) as usize
    })
}

fn unpack(mut code: usize) -> Ast {
    let mut ast = MIN;
    for i in (0..ast.len()).rev() {
        let radix = (MAX[i] - MIN[i] + 1) as usize;
        ast[i] += (code % radix) as i32;
        code /= radix;
    }
    assert_eq!(code, 0);
    ast
}

fn emit(
    mut out: impl Write,
    split: &str,
    rows: &[Input],
    runs: &[Run],
) -> Result<(), Box<dyn std::error::Error>> {
    let mut write = |prediction: Prediction| -> Result<(), Box<dyn std::error::Error>> {
        serde_json::to_writer(&mut out, &prediction)?;
        writeln!(out)?;
        Ok(())
    };
    for row in rows {
        let lossless = pack(row.v);
        write(Prediction {
            split,
            id: &row.id,
            arm: "lossless",
            bits: 26,
            seed: 0,
            code: vec![lossless],
            decoded: unpack(lossless),
        })?;
        for run in runs {
            for arm in [
                "rvq",
                "joint_shared",
                "joint_fit",
                "guard_protected",
                "guard_joint",
            ] {
                let mut decoded = MIN;
                let mut code = Vec::with_capacity(10);
                let protected = matches!(arm, "guard_protected" | "guard_joint");
                if protected {
                    for i in [0, 1, 2, 8] {
                        code.push((row.v[i] - MIN[i]) as usize);
                        decoded[i] = row.v[i];
                    }
                }
                let tables = if matches!(arm, "joint_fit" | "guard_joint") {
                    &run.fitted_joint
                } else {
                    &run.greedy
                };
                let skip = if protected { 2 } else { 0 };
                for (block, table) in BLOCKS.into_iter().zip(tables).skip(skip) {
                    let point = normalize(row.v, block);
                    let indices = if arm.starts_with("joint_") || arm == "guard_joint" {
                        table.joint(point)
                    } else {
                        table.greedy(point)
                    };
                    denormalize(table.decode(indices), block, &mut decoded);
                    code.extend(indices);
                }
                let bits = if protected {
                    12 + 6 * run.width
                } else {
                    10 * run.width
                };
                write(Prediction {
                    split,
                    id: &row.id,
                    arm,
                    bits,
                    seed: run.seed,
                    code,
                    decoded,
                })?;
            }
        }
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let mut rows: Vec<Input> = Vec::new();
    for line in io::stdin().lock().lines() {
        let row: Input = serde_json::from_str(&line?)?;
        assert!((0..row.v.len()).all(|i| (MIN[i]..=MAX[i]).contains(&row.v[i])));
        rows.push(row);
    }
    assert!(!rows.is_empty() && rows.windows(2).all(|pair| pair[0].id < pair[1].id));
    let out = io::BufWriter::new(io::stdout().lock());
    match args.as_slice() {
        [command] if command == "fit" => serde_json::to_writer(out, &fit(&rows))?,
        [command, split, tables]
            if command == "encode" && matches!(split.as_str(), "dev" | "test") =>
        {
            let runs: Vec<Run> = serde_json::from_reader(std::fs::File::open(tables)?)?;
            emit(out, split, &rows, &runs)?;
        }
        _ => return Err("usage: violet-x19-codec [fit | encode dev/test CODEBOOKS]".into()),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixed_radix_round_trip_reaches_boundaries() {
        assert_eq!(pack(MIN), 0);
        assert_eq!(pack(MAX), 66_827_375);
        assert_eq!(unpack(pack(MIN)), MIN);
        assert_eq!(unpack(pack(MAX)), MAX);
        let middle = [1, -2, 18, 3, -3, 2, 1, -1, 0, 1];
        assert_eq!(unpack(pack(middle)), middle);
    }

    #[test]
    fn joint_search_can_recover_a_combination_that_greedy_misses() {
        let tables = Tables {
            coarse: vec![[0.0; 3], [2.0, 0.0, 0.0]],
            fine: vec![[0.0; 3], [1.25, 0.0, 0.0]],
        };
        let point = [1.25, 0.0, 0.0];
        assert_eq!(tables.greedy(point), [1, 0]);
        assert_eq!(tables.joint(point), [0, 1]);
        assert_eq!(tables.decode(tables.joint(point)), point);
    }
}
