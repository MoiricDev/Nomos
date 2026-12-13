//! Compare the executable Rust reference with the mathematical result on up to three values.
include!("../local-benchmarks/tasks/rust-streak/reference.rs");

#[kani::proof]
#[kani::unwind(5)]
fn streak_matches_bounded_specification() {
    let values: [i64; 3] = kani::any();
    let threshold: u64 = kani::any();
    let near = |a: i64, b: i64| (i128::from(a) - i128::from(b)).abs() <= i128::from(threshold);
    let left = near(values[0], values[1]);
    let right = near(values[1], values[2]);

    assert_eq!(longest_streak(&[], threshold), 0);
    assert_eq!(longest_streak(&values[..1], threshold), 1);
    assert_eq!(
        longest_streak(&values[..2], threshold),
        if left { 2 } else { 1 }
    );
    let expected = match (left, right) {
        (true, true) => 3,
        (false, false) => 1,
        _ => 2,
    };
    assert_eq!(longest_streak(&values, threshold), expected);
}
