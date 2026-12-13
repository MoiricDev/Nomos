#![forbid(unsafe_code)]

#[path = "x50_semantic_run/config.rs"]
mod config;
#[path = "x50_semantic_run/decision.rs"]
mod decision;
#[path = "../x50/process.rs"]
mod process;
#[path = "x50_semantic_run/protocol.rs"]
mod protocol;
#[path = "x50_semantic_run/run.rs"]
mod run;
#[path = "x50_semantic_run/schema.rs"]
mod schema;
#[path = "x50_semantic_run/score.rs"]
mod score;

use std::path::PathBuf;

use anyhow::Result;
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(about = "Run and independently score the X-50 Train-only semantic decision cohort")]
struct Args {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Send candidate user turns to a real BARB session and freeze the raw responses.
    Run {
        #[arg(long)]
        candidates: PathBuf,
        #[arg(long)]
        config: PathBuf,
        #[arg(long)]
        output_dir: PathBuf,
    },
    /// Score immutable candidate responses against the separate Train-only key.
    Score {
        #[arg(long)]
        candidates: PathBuf,
        #[arg(long)]
        frozen: PathBuf,
        #[arg(long)]
        expectations: PathBuf,
        #[arg(long)]
        output: PathBuf,
    },
}

fn main() -> Result<()> {
    match Args::parse().command {
        Command::Run {
            candidates,
            config,
            output_dir,
        } => run::run(&candidates, &config, &output_dir),
        Command::Score {
            candidates,
            frozen,
            expectations,
            output,
        } => score::score(&candidates, &frozen, &expectations, &output),
    }
}
