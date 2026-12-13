mod case;
mod features;
mod model;

use std::fs::OpenOptions;
use std::io::{self, BufRead, BufReader, BufWriter, Write};

use serde::Serialize;

use case::{Request, StudyResult};
use model::{Arm, Model, TrainingRow};

#[derive(Serialize)]
struct Prediction<'a> {
    id: &'a str,
    prediction: Vec<String>,
}

fn fit(train: &str, output: &str, arm: &str, seed: &str, ridge: &str) -> StudyResult<()> {
    let arm = Arm::parse(arm)?;
    let seed = seed.parse::<u64>().map_err(|error| error.to_string())?;
    let ridge = ridge.parse::<f64>().map_err(|error| error.to_string())?;
    let file = std::fs::File::open(train).map_err(|error| error.to_string())?;
    let mut rows = Vec::new();
    for line in BufReader::new(file).lines() {
        let row: TrainingRow = serde_json::from_str(&line.map_err(|error| error.to_string())?)
            .map_err(|error| error.to_string())?;
        rows.push(row);
    }
    let model = Model::fit(arm, seed, ridge, &rows)?;
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)
        .map_err(|error| error.to_string())?;
    let mut file = BufWriter::new(file);
    serde_json::to_writer(&mut file, &model).map_err(|error| error.to_string())?;
    file.flush().map_err(|error| error.to_string())
}

fn predict(model: &str) -> StudyResult<()> {
    let file = std::fs::File::open(model).map_err(|error| error.to_string())?;
    let model: Model =
        serde_json::from_reader(BufReader::new(file)).map_err(|error| error.to_string())?;
    let mut out = BufWriter::new(io::stdout().lock());
    writeln!(out, "{{\"ready\":true}}")
        .and_then(|()| out.flush())
        .map_err(|error| error.to_string())?;

    for input in io::stdin().lock().lines() {
        let input = input.map_err(|error| error.to_string())?;
        let request: Request = serde_json::from_str(&input).map_err(|error| error.to_string())?;
        let prediction = Prediction {
            id: &request.id,
            prediction: model.rank(&request)?,
        };
        serde_json::to_writer(&mut out, &prediction).map_err(|error| error.to_string())?;
        writeln!(out)
            .and_then(|()| out.flush())
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn main() {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let status = match args.as_slice() {
        [command, train, output, arm, seed, ridge] if command == "fit" => {
            fit(train, output, arm, seed, ridge)
        }
        [command, model] if command == "predict" => predict(model),
        _ => Err("usage: fit TRAIN MODEL ARM SEED RIDGE | predict MODEL".into()),
    };
    if let Err(error) = status {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
