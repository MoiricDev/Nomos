use std::{fs, io, process::ExitCode};

fn main() -> io::Result<ExitCode> {
    let prediction = fs::read("/score/prediction")?;
    let expected = fs::read("/score/expected")?;
    Ok(if prediction == expected {
        println!("match");
        ExitCode::SUCCESS
    } else {
        println!("mismatch");
        ExitCode::from(1)
    })
}
