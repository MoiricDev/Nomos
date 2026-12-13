use std::io::{self, Read};

include!("/candidate/answer.rs");

fn main() -> io::Result<()> {
    let mut input = String::new();
    io::stdin().read_to_string(&mut input)?;
    let mut tokens = input.split_ascii_whitespace();
    let cases: usize = tokens.next().unwrap().parse().unwrap();
    for _ in 0..cases {
        let max_gap = tokens.next().unwrap().parse().unwrap();
        let length = tokens.next().unwrap().parse().unwrap();
        let values: Vec<i64> = tokens
            .by_ref()
            .take(length)
            .map(|value| value.parse().unwrap())
            .collect();
        println!("{}", longest_streak(&values, max_gap));
    }
    assert!(tokens.next().is_none());
    Ok(())
}
