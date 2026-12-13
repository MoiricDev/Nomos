use std::io::{self, Read};

include!("/candidate/answer.rs");

fn main() -> io::Result<()> {
    let mut input = String::new();
    io::stdin().read_to_string(&mut input)?;
    print!("{}", solve(&input));
    Ok(())
}
