#[path = "../dataset.rs"]
mod dataset;

fn main() -> violet_x15::Result<()> {
    dataset::run(std::env::args_os().skip(1).collect())
}
