use serde::de::DeserializeOwned;
use std::{
    env,
    fs::File,
    io::{self, BufReader},
};
use violet_x29_statistics::{adjudicate, catalog::catalog};

fn load<T: DeserializeOwned>(path: &str) -> Result<T, Box<dyn std::error::Error>> {
    Ok(serde_json::from_reader(BufReader::new(File::open(path)?))?)
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args().skip(1).collect();
    let output = io::stdout().lock();
    match args.as_slice() {
        [one] if one == "catalog" => serde_json::to_writer_pretty(output, &catalog())?,
        [manifest, grades] => {
            let manifest = load(manifest)?;
            let grades = load(grades)?;
            serde_json::to_writer_pretty(output, &adjudicate(&manifest, &grades)?)?;
        }
        _ => {
            return Err(
                "usage: violet-x29-statistics catalog | MANIFEST.json EVIDENCE.json".into(),
            );
        }
    }
    println!();
    Ok(())
}
