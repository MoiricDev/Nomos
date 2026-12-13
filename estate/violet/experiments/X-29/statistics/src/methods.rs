use num_rational::BigRational;
use num_traits::{ToPrimitive, Zero};
use serde::Serialize;
use std::collections::BTreeMap;

pub type Rational = BigRational;

pub fn fraction(num: u64, den: u64) -> Rational {
    Rational::new(num.into(), den.into())
}

pub fn decimal(value: &Rational) -> f64 {
    value.to_f64().expect("normalized score is finite")
}

// Binomial probabilities by successive Bernoulli convolutions. The registered
// datasets have at most 64 clusters. This also works at probability 0 and 1.
fn binomial_upper(n: usize, from: usize, probability: f64) -> f64 {
    let mut masses = vec![0.0; n + 1];
    masses[0] = 1.0;
    for count in 1..=n {
        for successes in (1..=count).rev() {
            masses[successes] =
                masses[successes] * (1.0 - probability) + masses[successes - 1] * probability;
        }
        masses[0] *= 1.0 - probability;
    }
    masses[from..].iter().sum::<f64>().clamp(0.0, 1.0)
}

// Lower Clopper-Pearson endpoint, solving Pr_p(X >= observed) = .025.
fn exact_lower(n: usize, observed: usize) -> f64 {
    if observed == 0 {
        return 0.0;
    }
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..60 {
        let mid = (lo + hi) * 0.5;
        if binomial_upper(n, observed, mid) < 0.025 {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    (lo + hi) * 0.5
}

pub fn sign(wins: usize, losses: usize) -> (f64, Option<[f64; 2]>) {
    let n = wins + losses;
    if n == 0 {
        return (1.0, None);
    }
    (
        binomial_upper(n, wins, 0.5),
        Some([exact_lower(n, wins), 1.0 - exact_lower(n, losses)]),
    )
}

struct SplitMix64(u64);
impl SplitMix64 {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }
    fn index(&mut self, n: usize) -> usize {
        let bound = n as u64;
        let threshold = bound.wrapping_neg() % bound;
        loop {
            let value = self.next();
            if value >= threshold {
                return (value % bound) as usize;
            }
        }
    }
}

pub fn bootstrap(deltas: &[f64]) -> [f64; 2] {
    let mut random = SplitMix64(28_112_026);
    let mut estimates = Vec::with_capacity(10_000);
    for _ in 0..10_000 {
        let sum: f64 = (0..deltas.len())
            .map(|_| deltas[random.index(deltas.len())])
            .sum();
        estimates.push(sum / deltas.len() as f64);
    }
    estimates.sort_unstable_by(f64::total_cmp);
    let percentile = |probability: f64| {
        let index = probability * (estimates.len() - 1) as f64;
        let (lo, hi) = (index.floor() as usize, index.ceil() as usize);
        estimates[lo] + index.fract() * (estimates[hi] - estimates[lo])
    };
    [percentile(0.025), percentile(0.975)]
}

pub fn holm(values: &[f64; 3]) -> [f64; 3] {
    let mut order = [0, 1, 2];
    order.sort_by(|a, b| values[*a].total_cmp(&values[*b]));
    let mut adjusted = [1.0; 3];
    let mut previous: f64 = 0.0;
    for (rank, lane) in order.into_iter().enumerate() {
        previous = previous.max((3 - rank) as f64 * values[lane]).min(1.0);
        adjusted[lane] = previous;
    }
    adjusted
}

#[derive(Default)]
pub struct Accumulator {
    pub n: u64,
    pub candidate: Rational,
    pub control: Rational,
}

#[derive(Serialize)]
pub struct Cluster {
    pub id: String,
    pub roots: u64,
    pub candidate_mean: f64,
    pub control_mean: f64,
    pub delta: f64,
}

#[derive(Serialize)]
pub struct Summary {
    pub clusters: Vec<Cluster>,
    pub candidate_mean: f64,
    pub control_mean: f64,
    pub mean_difference: f64,
    pub practical_threshold_met: bool,
    pub wins: usize,
    pub ties: usize,
    pub losses: usize,
    pub descriptive_sign_p: Option<f64>,
    pub conditional_win_interval_95: Option<[f64; 2]>,
    pub mean_difference_bootstrap_95: Option<[f64; 2]>,
}

pub fn summarize(
    groups: BTreeMap<String, Accumulator>,
    inference_available: bool,
) -> Option<Summary> {
    if groups.is_empty() {
        return None;
    }
    let n_groups = fraction(groups.len() as u64, 1);
    let mut clusters = Vec::with_capacity(groups.len());
    let (mut candidate, mut control) = (Rational::zero(), Rational::zero());
    let (mut wins, mut ties, mut losses) = (0, 0, 0);
    for (id, group) in groups {
        let n = fraction(group.n, 1);
        let a = group.candidate / &n;
        let b = group.control / &n;
        match a.cmp(&b) {
            std::cmp::Ordering::Greater => wins += 1,
            std::cmp::Ordering::Equal => ties += 1,
            std::cmp::Ordering::Less => losses += 1,
        }
        clusters.push(Cluster {
            id,
            roots: group.n,
            candidate_mean: decimal(&a),
            control_mean: decimal(&b),
            delta: decimal(&(&a - &b)),
        });
        candidate += a;
        control += b;
    }
    candidate /= &n_groups;
    control /= &n_groups;
    let delta = &candidate - &control;
    let (p, interval) = if inference_available {
        let (p, interval) = sign(wins, losses);
        (Some(p), interval)
    } else {
        (None, None)
    };
    let bootstrap_interval = inference_available.then(|| {
        let deltas = clusters.iter().map(|c| c.delta).collect::<Vec<_>>();
        bootstrap(&deltas)
    });
    Some(Summary {
        clusters,
        candidate_mean: decimal(&candidate),
        control_mean: decimal(&control),
        mean_difference: decimal(&delta),
        practical_threshold_met: delta >= fraction(1, 20),
        wins,
        ties,
        losses,
        descriptive_sign_p: p,
        conditional_win_interval_95: interval,
        mean_difference_bootstrap_95: bootstrap_interval,
    })
}
