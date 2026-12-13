use super::{Suite, compare};

#[test]
fn paired_effect_retains_ties_and_exact_degenerate_intervals() {
    let pairs = [(true, false), (true, true), (false, true), (false, false)];
    let row = compare(Suite::Dev, None, &pairs, 42);
    assert_eq!((row.wins, row.losses, row.ties), (1, 1, 2));
    assert_eq!(row.paired_effect, 0.0);
    assert_eq!(row.k32_rate, row.control_rate);
    let row = compare(Suite::SansIo, None, &[(true, false); 48], 42);
    assert_eq!(row.bootstrap_ci95, [1.0, 1.0]);
}
