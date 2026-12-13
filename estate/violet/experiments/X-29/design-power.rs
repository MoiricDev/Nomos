// Prospective exact power of one directional sign comparison at the first Holm cutoff.
// Compile using rustc 1.100.0 --edition=2024; requires only the standard library.
fn binomial(n: usize, probability: f64) -> Vec<f64> {
    let mut distribution = vec![0.0; n + 1];
    distribution[0] = 1.0;
    for trial in 1..=n {
        for hits in (1..=trial).rev() {
            distribution[hits] = distribution[hits] * (1.0 - probability)
                + distribution[hits - 1] * probability;
        }
        distribution[0] *= 1.0 - probability;
    }
    distribution
}

fn probability_of_rejection(n: usize, tie_rate: f64, directional_win_rate: f64) -> f64 {
    let mut probability = 0.0;
    for (discordant, count_mass) in binomial(n, 1.0 - tie_rate).into_iter().enumerate() {
        let null = binomial(discordant, 0.5);
        let alternative = binomial(discordant, directional_win_rate);
        let mut null_tail = 0.0;
        for wins in (0..=discordant).rev() {
            null_tail += null[wins];
            if null_tail <= 0.05 / 3.0 {
                probability += count_mass * alternative[wins];
            }
        }
    }
    probability
}

fn main() {
    assert_eq!(probability_of_rejection(5, 0.0, 1.0), 0.0);
    assert_eq!(probability_of_rejection(6, 0.0, 1.0), 1.0);
    assert!((probability_of_rejection(6, 0.0, 0.5) - 1.0 / 64.0).abs() < 1e-12);
    println!("clusters,tie_rate,win_given_nontie,rejection_probability");
    for n in [6, 8, 10, 16, 21, 30, 60, 64] {
        for (ties, wins) in [(0.25, 0.50), (0.25, 0.70), (0.10, 0.80)] {
            println!("{n},{ties:.2},{wins:.2},{:.8}", probability_of_rejection(n, ties, wins));
        }
    }
}
