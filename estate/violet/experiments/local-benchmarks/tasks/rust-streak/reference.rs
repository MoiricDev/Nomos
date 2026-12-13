fn longest_streak(values: &[i64], max_gap: u64) -> usize {
    if values.is_empty() {
        return 0;
    }
    let mut best = 1;
    let mut current = 1;
    for pair in values.windows(2) {
        if pair[0].abs_diff(pair[1]) <= max_gap {
            current += 1;
            best = best.max(current);
        } else {
            current = 1;
        }
    }
    best
}
