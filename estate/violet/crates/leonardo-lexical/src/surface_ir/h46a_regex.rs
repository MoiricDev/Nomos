//! General DFA-safe integer range regex builder (`exact_int_range_regex`)
//! without leading zeros for Study X-46 `H46a` wire schemas.
#![forbid(unsafe_code)]

fn digit_class(lo: u8, hi: u8) -> String {
    if lo == hi {
        (lo as char).to_string()
    } else {
        format!("[{}-{}]", lo as char, hi as char)
    }
}

fn repeat_digits(n: usize) -> String {
    match n {
        0 => String::new(),
        1 => "[0-9]".into(),
        m => format!("[0-9]{{{m}}}"),
    }
}

fn push_same_len_range(sa: &str, sb: &str, out: &mut Vec<String>) {
    let (a, b, n) = (sa.as_bytes(), sb.as_bytes(), sa.len());
    let k = (0..n).take_while(|&i| a[i] == b[i]).count();
    if k == n {
        out.push(sa.to_string());
        return;
    }
    let prefix = &sa[..k];
    let a_zero = a[k + 1..].iter().all(|&c| c == b'0');
    let b_nine = b[k + 1..].iter().all(|&c| c == b'9');
    if a_zero && b_nine {
        out.push(format!(
            "{prefix}{}{}",
            digit_class(a[k], b[k]),
            repeat_digits(n - k - 1)
        ));
        return;
    }
    let mid_lo = if a_zero {
        a[k]
    } else {
        let right = format!("{}{}", &sa[..=k], "9".repeat(n - k - 1));
        push_same_len_range(sa, &right, out);
        a[k] + 1
    };
    let mid_hi = if b_nine { b[k] } else { b[k] - 1 };
    if mid_lo <= mid_hi {
        out.push(format!(
            "{prefix}{}{}",
            digit_class(mid_lo, mid_hi),
            repeat_digits(n - k - 1)
        ));
    }
    if !b_nine {
        let left = format!("{}{}", &sb[..=k], "0".repeat(n - k - 1));
        push_same_len_range(&left, sb, out);
    }
}

fn unsigned_range_parts(lo: u64, hi: u64) -> Vec<String> {
    let digits = |v: u64| if v == 0 { 1 } else { v.ilog10() + 1 };
    let mut out = Vec::new();
    for d in digits(lo)..=digits(hi) {
        let d_min = if d == 1 { 0 } else { 10u64.pow(d - 1) };
        let d_max = 10u64.checked_pow(d).map_or(u64::MAX, |p| p - 1);
        push_same_len_range(
            &lo.max(d_min).to_string(),
            &hi.min(d_max).to_string(),
            &mut out,
        );
    }
    out
}

/// Build an exact, leading-zero-free, DFA-friendly regex matching decimal integers in `[min, max]`.
pub fn exact_int_range_regex(min: i64, max: i64) -> String {
    if min > max {
        return r"[^\s\S]".into();
    }
    if min == max {
        return min.to_string();
    }
    let mut branches = Vec::new();
    if min < 0 {
        let neg_lo = if max < 0 { max.unsigned_abs() } else { 1 };
        for part in unsigned_range_parts(neg_lo, min.unsigned_abs()) {
            branches.push(format!("-{part}"));
        }
    }
    if max >= 0 {
        let pos_lo = if min > 0 { min as u64 } else { 0 };
        branches.extend(unsigned_range_parts(pos_lo, max as u64));
    }
    if branches.len() == 1 {
        branches.into_iter().next().unwrap_or_default()
    } else {
        format!("({})", branches.join("|"))
    }
}
