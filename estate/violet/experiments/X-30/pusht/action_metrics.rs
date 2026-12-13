//! Compare action-conditioned forecasts with independently executed endpoints.

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::io;

const WIDTH: usize = 192;
const BRANCHES: usize = 4;
const EMBEDDINGS: usize = BRANCHES * WIDTH;
const ROOTS: usize = 32;
const FIRST: u32 = 431100;
const TIE: f64 = 1e-9;
const PUSHES: [(usize, usize); 3] = [(0, 1), (0, 2), (1, 2)];
const RETREAT: [(usize, usize); 3] = [(0, 3), (1, 3), (2, 3)];

fn rows(path: &str, width: usize) -> io::Result<BTreeMap<u32, Vec<f64>>> {
    let bad = || {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("invalid rows in {path}"),
        )
    };
    let mut rows = BTreeMap::new();
    for line in fs::read_to_string(path)?.lines() {
        let mut columns = line.split('\t');
        let id = columns
            .next()
            .and_then(|s| s.strip_suffix(":native"))
            .and_then(|s| s.parse().ok())
            .ok_or_else(bad)?;
        let values = columns
            .map(str::parse::<f64>)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| bad())?;
        if values.len() != width
            || values.iter().any(|v| !v.is_finite())
            || rows.insert(id, values).is_some()
        {
            return Err(bad());
        }
    }
    if rows.keys().copied().ne(FIRST..FIRST + ROOTS as u32) {
        return Err(bad());
    }
    Ok(rows)
}

fn embedding(flat: &[f64], branch: usize) -> &[f64] {
    &flat[branch * WIDTH..(branch + 1) * WIDTH]
}

fn mse(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(a, b)| (a - b).powi(2)).sum::<f64>() / WIDTH as f64
}

fn swap_margin(predicted: &[f64], observed: &[f64], i: usize, j: usize) -> f64 {
    let (a, b) = (embedding(predicted, i), embedding(predicted, j));
    let (c, d) = (embedding(observed, i), embedding(observed, j));
    a.iter()
        .zip(b)
        .zip(c.iter().zip(d))
        .map(|((a, b), (c, d))| (a - b) * (c - d))
        .sum::<f64>()
        / WIDTH as f64
}

fn average(values: impl Iterator<Item = f64> + Clone) -> f64 {
    values.clone().sum::<f64>() / values.count() as f64
}

fn pair_mean(predicted: &[f64], observed: &[f64], pairs: &[(usize, usize)]) -> f64 {
    average(
        pairs
            .iter()
            .map(|&(i, j)| swap_margin(predicted, observed, i, j)),
    )
}

fn credit(margin: f64) -> f64 {
    if margin.abs() <= TIE {
        0.5
    } else {
        f64::from(u8::from(margin > 0.0))
    }
}

fn retrieval(predicted: &[f64], observed: &[f64]) -> f64 {
    average((0..BRANCHES).map(|i| {
        let distances = std::array::from_fn::<_, BRANCHES, _>(|j| {
            mse(embedding(predicted, i), embedding(observed, j))
        });
        let best = distances.iter().copied().reduce(f64::min).unwrap();
        let ties = distances.iter().filter(|d| **d - best <= TIE).count();
        f64::from(u8::from(distances[i] - best <= TIE)) / ties as f64
    }))
}

fn lowest(values: &[f64]) -> usize {
    (0..values.len())
        .min_by(|&a, &b| values[a].total_cmp(&values[b]).then(a.cmp(&b)))
        .unwrap()
}

fn run(paths: &[String]) -> io::Result<()> {
    let predictions = rows(&paths[0], EMBEDDINGS + WIDTH + BRANCHES)?;
    let endpoints = rows(&paths[1], 2 * (EMBEDDINGS + BRANCHES))?;
    let physical = rows(&paths[2], 17)?;
    let names = [
        "push_margin_native",
        "push_margin_block_only",
        "retreat_margin_native",
        "retreat_margin_block_only",
        "native_endpoint_top1",
        "block_only_endpoint_top1",
        "forecast_mse",
        "persistence_mse",
        "same_heading_advantage_native",
        "same_heading_advantage_block_only",
        "opposite_order_native_margin",
        "opposite_order_block_only_margin",
        "opposite_order_native_credit",
        "opposite_order_block_only_credit",
        "opposite_order_polygon_iou",
        "moved_push_pairs",
        "goal_iou_forecast",
        "goal_iou_native_endpoint",
        "goal_iou_block_only_endpoint",
        "goal_iou_pixel",
        "goal_iou_exact",
        "goal_forecast_branch",
        "goal_native_endpoint_branch",
        "goal_block_only_endpoint_branch",
    ];
    println!("id\t{}", names.join("\t"));
    for (&seed, p) in &predictions {
        let e = &endpoints[&seed];
        let q = &physical[&seed];
        if q[..4]
            .iter()
            .chain(&q[16..17])
            .any(|x| !(0.0..=1.0).contains(x))
            || q[8..16].iter().any(|x| *x < 0.0)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid physical evidence",
            ));
        }
        let native = &e[..EMBEDDINGS];
        let block = &e[EMBEDDINGS + BRANCHES..2 * EMBEDDINGS + BRANCHES];
        let own_native = pair_mean(p, native, &PUSHES);
        let own_block = pair_mean(p, block, &PUSHES);
        let other_starts = predictions
            .iter()
            .filter(|&(&other, _)| other != seed && other % 4 == seed % 4);
        let foreign_native = average(
            other_starts
                .clone()
                .map(|(_, donor)| pair_mean(donor, native, &PUSHES)),
        );
        let foreign_block =
            average(other_starts.map(|(_, donor)| pair_mean(donor, block, &PUSHES)));
        let order_native = swap_margin(p, native, 1, 2);
        let order_block = swap_margin(p, block, 1, 2);
        let forecast_choice = lowest(&p[EMBEDDINGS + WIDTH..]);
        let native_choice = lowest(&e[EMBEDDINGS..EMBEDDINGS + BRANCHES]);
        let block_choice = lowest(&e[2 * EMBEDDINGS + BRANCHES..]);
        let pixel_choice = lowest(&q[4..8].iter().map(|x| -x).collect::<Vec<_>>());
        let moved = PUSHES
            .iter()
            .filter(|&&(i, j)| {
                q[8 + i] > 5.0 && q[8 + j] > 5.0 && q[12 + i] > 0.0 && q[12 + j] > 0.0
            })
            .count();
        let values = [
            own_native,
            own_block,
            pair_mean(p, native, &RETREAT),
            pair_mean(p, block, &RETREAT),
            retrieval(p, native),
            retrieval(p, block),
            average((0..BRANCHES).map(|i| mse(embedding(p, i), embedding(native, i)))),
            average((0..BRANCHES).map(|i| mse(embedding(p, BRANCHES), embedding(native, i)))),
            own_native - foreign_native,
            own_block - foreign_block,
            order_native,
            order_block,
            credit(order_native),
            credit(order_block),
            q[16],
            moved as f64,
            q[forecast_choice],
            q[native_choice],
            q[block_choice],
            q[pixel_choice],
            q[..4].iter().copied().reduce(f64::max).unwrap(),
            forecast_choice as f64,
            native_choice as f64,
            block_choice as f64,
        ];
        print!("{seed}:native");
        for value in values {
            print!("\t{value:.12}");
        }
        println!();
    }
    Ok(())
}

fn main() -> io::Result<()> {
    let paths: Vec<_> = env::args().skip(1).collect();
    if paths.len() != 3 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected forecasts, endpoints, physical TSV",
        ));
    }
    run(&paths)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matched_swap_margin_is_invariant_to_endpoint_offsets() {
        let vector = |a, b| [vec![a; WIDTH], vec![b; WIDTH]].concat();
        let p = vector(1.0, 3.0);
        assert_eq!(swap_margin(&p, &vector(5.0, 9.0), 0, 1), 8.0);
        assert_eq!(swap_margin(&p, &vector(9.0, 5.0), 0, 1), -8.0);
        assert_eq!(credit(swap_margin(&p, &vector(5.0, 5.0), 0, 1)), 0.5);
    }

    #[test]
    fn tied_endpoint_retrieval_does_not_get_full_credit() {
        let p = vec![0.0; EMBEDDINGS];
        assert_eq!(retrieval(&p, &p), 0.25);
        assert_eq!(lowest(&[2.0, 1.0, 1.0]), 1);
    }
}
