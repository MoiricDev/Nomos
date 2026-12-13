use crate::{Result, WARMED_STEPS, WARMUPS, measurement};
use serde::Serialize;
use std::{env, fs, io::ErrorKind, path::Path};

pub const BATCH: usize = 32;
pub const FEATURES: usize = 12;
pub const CLASSES: usize = 8;
pub const UPDATES: usize = 16;
pub const RATE: f32 = 0.5;

pub struct Minibatch {
    pub inputs: Vec<f32>,
    pub targets: Vec<f32>,
    pub start_weights: Vec<f32>,
}

pub fn minibatch() -> Minibatch {
    let mut inputs = vec![0.; BATCH * FEATURES];
    let mut targets = vec![0.; BATCH * CLASSES];
    let mut row = 0;
    // Stratified development batch for reversible bounded motion at capacity 7.
    // The last two features encode the direction from a preceding observed move.
    for direction in [-1_i32, 1] {
        for action in [1_i32, -1] {
            for level in 0..CLASSES {
                let offset = row * FEATURES;
                inputs[offset + level] = 1.;
                inputs[offset + if action == 1 { 8 } else { 9 }] = 1.;
                inputs[offset + if direction == 1 { 10 } else { 11 }] = 1.;
                let next = (level as i32 + direction * action).clamp(0, CLASSES as i32 - 1);
                targets[row * CLASSES + next as usize] = 1.;
                row += 1;
            }
        }
    }
    let start_weights = (0..FEATURES * CLASSES)
        .map(|i| ((i as i32 % 13) - 6) as f32 / 128.)
        .collect();
    Minibatch {
        inputs,
        targets,
        start_weights,
    }
}

#[derive(Serialize)]
pub struct Trial {
    pub synchronized_train_ns: u64,
    pub final_loss: f32,
    pub final_weights: Vec<f32>,
}

fn reference(fixture: &Minibatch) -> (f32, Vec<f32>) {
    let mut weights = fixture.start_weights.clone();
    let mut loss = 0.;
    let n = (BATCH * CLASSES) as f32;
    for _ in 0..UPDATES {
        loss = 0.;
        let mut gradient = [0.; FEATURES * CLASSES];
        for (features, target) in fixture
            .inputs
            .chunks_exact(FEATURES)
            .zip(fixture.targets.chunks_exact(CLASSES))
        {
            for class in 0..CLASSES {
                let prediction = features
                    .iter()
                    .zip(weights.chunks_exact(CLASSES))
                    .map(|(input, row)| input * row[class])
                    .sum::<f32>();
                let error = prediction - target[class];
                loss += error * error / n;
                for (row, input) in features.iter().enumerate() {
                    gradient[row * CLASSES + class] += 2. * error * input / n;
                }
            }
        }
        for (weight, derivative) in weights.iter_mut().zip(gradient) {
            *weight -= RATE * derivative;
        }
    }
    (loss, weights)
}

fn device_peak() -> Result<Option<u64>> {
    let cgroup = fs::read_to_string("/proc/self/cgroup")?;
    let leaf = cgroup
        .lines()
        .find_map(|line| line.strip_prefix("0::/"))
        .ok_or("worker lacks a unified cgroup")?;
    let peak = match fs::read_to_string(Path::new("/sys/fs/cgroup").join(leaf).join("dmem.peak")) {
        Ok(peak) => peak,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let resource = format!("nvidia/{}/vidmem", env::var("VIOLET_GPU_BDF")?);
    let bytes = peak
        .lines()
        .filter_map(|line| line.split_once(' '))
        .find_map(|(key, value)| (key == resource).then_some(value))
        .ok_or("missing worker GPU memory counter")?
        .trim()
        .parse::<u64>()?;
    let limit = env::var("VIOLET_GPU_HARD_MIB")?.parse::<u64>()? * 1024 * 1024;
    if bytes == 0 || bytes > limit {
        return Err("peak GPU charge is outside the worker limit".into());
    }
    Ok(Some(bytes))
}

pub fn run(
    backend: &str,
    toolkit: &str,
    mut train: impl FnMut(&Minibatch) -> Result<Trial>,
) -> Result<()> {
    let batch = minibatch();
    let expected = reference(&batch);
    let mut checked = || -> Result<Trial> {
        let trial = train(&batch)?;
        let loss = measurement(&[trial.final_loss], &[expected.0])?;
        let weights = measurement(&trial.final_weights, &expected.1)?;
        if !loss.passed || !weights.passed || trial.synchronized_train_ns == 0 {
            return Err("development workload failed independent CPU parity".into());
        }
        Ok(trial)
    };
    let cold = checked()?;
    for _ in 0..WARMUPS {
        checked()?;
    }
    let warm = (0..WARMED_STEPS)
        .map(|_| checked())
        .collect::<Result<Vec<_>>>()?;
    let device_peak_bytes = device_peak()?;
    serde_json::to_writer_pretty(
        std::io::stdout().lock(),
        &serde_json::json!({
            "protocol": "backend-selection-v1", "backend": backend, "toolkit": toolkit,
            "batch": BATCH, "features": FEATURES, "classes": CLASSES, "updates": UPDATES,
            "warmups": WARMUPS, "cpu_parity": true, "cold": cold, "warmed": warm,
            "kernel_device_peak_bytes": device_peak_bytes,
        }),
    )?;
    println!();
    Ok(())
}
