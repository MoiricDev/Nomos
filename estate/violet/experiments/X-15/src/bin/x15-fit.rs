#[allow(dead_code)]
#[path = "../model.rs"]
mod model;

#[path = "../training.rs"]
mod training;

fn main() -> violet_x15::Result<()> {
    training::run(std::env::args_os().skip(1).collect())
}
