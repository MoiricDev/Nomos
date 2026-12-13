#[path = "../model.rs"]
mod model;

use model::{ModelFile, predict};
use serde::Serialize;
use std::io::{self, BufRead, BufWriter, Write};
use std::path::Path;
use violet_x15::{Query, Result};

#[derive(Serialize)]
struct Prediction {
    id: String,
    prediction: bool,
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [command, model] = args.as_slice() else {
        return Err("usage: x15-predict predict MODEL_PATH".into());
    };
    if command != "predict" {
        return Err("usage: x15-predict predict MODEL_PATH".into());
    }
    let model = ModelFile::load(Path::new(model))?;
    let mut output = BufWriter::new(io::stdout().lock());
    writeln!(output, "{{\"ready\":true}}")?;
    output.flush()?;
    for line in io::stdin().lock().lines() {
        let query: Query = serde_json::from_str(&line?)?;
        let prediction = predict(&query.case, &model.model)?;
        serde_json::to_writer(&mut output, &Prediction { id: query.id, prediction })?;
        output.write_all(b"\n")?;
        output.flush()?;
    }
    Ok(())
}
