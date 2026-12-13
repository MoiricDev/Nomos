use serde::{Deserialize, Serialize};
use std::error::Error;

pub mod backend_selection;

pub type Result<T> = std::result::Result<T, Box<dyn Error>>;
pub const FIXTURE_ID: &str = "affine-fp32-v1";
pub const PROTOCOL: &str = "x01-parity-v2";
pub const ABS_TOLERANCE: f64 = 1e-5;
pub const REL_TOLERANCE: f64 = 1e-4;
pub const WARMUPS: usize = 3;
pub const WARMED_STEPS: usize = 10;

#[derive(Deserialize)]
pub struct Fixture {
    pub rows: usize,
    pub cols: usize,
    pub batch: usize,
    pub inputs: [[f32; 3]; 2],
    pub weights: [[f32; 2]; 3],
    pub targets: [[f32; 2]; 2],
    pub learning_rate: f32,
    pub forward: [[f32; 2]; 2],
    pub loss: f32,
    pub gradient: [[f32; 2]; 3],
    pub updated_weights: [[f32; 2]; 3],
}

pub fn fixture() -> Fixture {
    let fixture: Fixture = serde_json::from_str(include_str!("../../fixture/affine-fp32-v1.json"))
        .expect("embedded frozen fixture");
    assert_eq!((fixture.batch, fixture.rows, fixture.cols), (2, 3, 2));
    fixture
}

#[derive(Debug, Deserialize, PartialEq, Serialize)]
pub struct Values {
    pub forward: Vec<f32>,
    pub loss: f32,
    pub gradient: Vec<f32>,
    pub updated_weights: Vec<f32>,
}

impl Fixture {
    pub fn expected(&self) -> Values {
        Values {
            forward: self.forward.into_iter().flatten().collect(),
            loss: self.loss,
            gradient: self.gradient.into_iter().flatten().collect(),
            updated_weights: self.updated_weights.into_iter().flatten().collect(),
        }
    }

    pub fn reference(&self) -> Values {
        let mut forward = Vec::new();
        let mut loss = 0.;
        let mut gradient = [[0.; 2]; 3];
        for (x, targets) in self.inputs.iter().zip(self.targets) {
            for (column, target) in targets.into_iter().enumerate() {
                let prediction = x
                    .iter()
                    .zip(self.weights)
                    .map(|(&feature, weights)| feature * weights[column])
                    .sum::<f32>();
                forward.push(prediction);
                let error = prediction - target;
                loss += error * error / 4.;
                for (row, &feature) in x.iter().enumerate() {
                    gradient[row][column] += error * feature / 2.;
                }
            }
        }
        Values {
            forward,
            loss,
            gradient: gradient.into_iter().flatten().collect(),
            updated_weights: self
                .weights
                .into_iter()
                .flatten()
                .zip(gradient.into_iter().flatten())
                .map(|(weight, derivative)| weight - self.learning_rate * derivative)
                .collect(),
        }
    }
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Step {
    pub synchronized_step_ns: u64,
    pub values: Values,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Candidate {
    pub fixture: String,
    pub protocol: String,
    pub backend: String,
    pub toolkit: String,
    pub dtype: String,
    pub cold: Step,
    pub warmup_count: usize,
    pub warmed: Vec<Step>,
}

impl Candidate {
    pub fn write(self) -> Result<()> {
        validate_candidate(&self, &self.backend)?;
        let expected = fixture().expected();
        // Refuse nonfinite outputs before serialization can replace them with null.
        for step in std::iter::once(&self.cold).chain(&self.warmed) {
            for (_, actual, expected) in sections(&step.values, &expected) {
                measurement(actual, expected)?;
            }
        }
        serde_json::to_writer_pretty(std::io::stdout().lock(), &self)?;
        println!();
        Ok(())
    }
}

pub fn run_trials(
    backend: &str,
    toolkit: &str,
    mut step: impl FnMut() -> Result<Step>,
) -> Result<Candidate> {
    let cold = step()?;
    for _ in 0..WARMUPS {
        step()?;
    }
    let warmed = (0..WARMED_STEPS).map(|_| step()).collect::<Result<_>>()?;
    Ok(Candidate {
        fixture: FIXTURE_ID.into(),
        protocol: PROTOCOL.into(),
        backend: backend.into(),
        toolkit: toolkit.into(),
        dtype: "f32".into(),
        cold,
        warmup_count: WARMUPS,
        warmed,
    })
}

pub fn require_cuda_environment(toolkit: &str, candle: bool) -> Result<()> {
    use std::{env, fs};
    let devices = env::var("CUDA_VISIBLE_DEVICES")?;
    let uuid = env::var("VIOLET_GPU_UUID")?;
    if !devices.starts_with("GPU-") || devices.contains(',') || uuid != devices {
        return Err("a qualified GPU worker must expose exactly one matching CUDA GPU UUID".into());
    }
    if env::var("VIOLET_X01_TOOLKIT")? != toolkit || env::var("CUDARC_CUDA_VERSION")? != "13040" {
        return Err("CUDA toolkit label or cudarc binding differs from the built candidate".into());
    }
    let home = fs::canonicalize(env::var_os("CUDA_HOME").ok_or("CUDA_HOME missing")?)?;
    let libs = fs::canonicalize(env::var_os("LD_LIBRARY_PATH").ok_or("LD_LIBRARY_PATH missing")?)?;
    if libs != fs::canonicalize(home.join("lib64"))? || !libs.starts_with(&home) {
        return Err("LD_LIBRARY_PATH must be the selected toolkit library root".into());
    }
    let (compiler, cublas, curand) = match toolkit {
        "13.5" => ("13.5.37", "13.10.0.20", "10.4.5.25"),
        "13.4.3" => ("13.4.92", "13.8.0.4", "10.4.4.72"),
        _ => return Err("unsupported CUDA toolkit".into()),
    };
    let nvcc = fs::canonicalize(home.join("bin/nvcc"))?;
    if !nvcc.starts_with(&home) {
        return Err("nvcc must resolve under the selected toolkit root".into());
    }
    let version = std::process::Command::new(nvcc).arg("--version").output()?;
    let expected_release = format!("V{compiler}");
    if !version.status.success()
        || !String::from_utf8(version.stdout)?
            .split(|c: char| c.is_ascii_whitespace() || c == ',')
            .any(|word| word == expected_release)
    {
        return Err("selected nvcc component release differs from the built candidate".into());
    }
    let mut libraries = vec![("libnvrtc.so", format!("libnvrtc.so.{compiler}"))];
    if candle {
        libraries.extend([
            ("libcudart.so.13", format!("libcudart.so.{compiler}")),
            ("libcublas.so.13", format!("libcublas.so.{cublas}")),
            ("libcublasLt.so.13", format!("libcublasLt.so.{cublas}")),
            ("libcurand.so.10", format!("libcurand.so.{curand}")),
        ]);
    }
    for (link, file) in libraries {
        if fs::canonicalize(libs.join(link))? != libs.join(file) {
            return Err(format!("unexpected CUDA component for {link}").into());
        }
    }
    Ok(())
}

pub fn validate_candidate(candidate: &Candidate, backend: &str) -> Result<()> {
    if candidate.backend != backend
        || candidate.protocol != PROTOCOL
        || candidate.fixture != FIXTURE_ID
        || candidate.dtype != "f32"
        || !matches!(candidate.toolkit.as_str(), "13.5" | "13.4.3")
        || candidate.warmup_count != WARMUPS
        || candidate.warmed.len() != WARMED_STEPS
    {
        return Err("wrong backend, fixture, toolkit, dtype or trial protocol".into());
    }
    Ok(())
}

pub fn sections<'a>(
    actual: &'a Values,
    expected: &'a Values,
) -> [(&'static str, &'a [f32], &'a [f32]); 4] {
    [
        ("forward", &actual.forward, &expected.forward),
        (
            "loss",
            std::slice::from_ref(&actual.loss),
            std::slice::from_ref(&expected.loss),
        ),
        ("gradient", &actual.gradient, &expected.gradient),
        (
            "sgd_weights",
            &actual.updated_weights,
            &expected.updated_weights,
        ),
    ]
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Measurement {
    pub max_absolute_error: f64,
    pub mean_absolute_error: f64,
    pub passed: bool,
}

pub fn measurement(actual: &[f32], expected: &[f32]) -> Result<Measurement> {
    if actual.is_empty() || actual.len() != expected.len() {
        return Err("dimension mismatch".into());
    }
    let mut passed = true;
    let mut max: f64 = 0.;
    let mut sum = 0.;
    for (&actual, &expected) in actual.iter().zip(expected) {
        if !actual.is_finite() || !expected.is_finite() {
            return Err("nonfinite tensor value".into());
        }
        let error = (f64::from(actual) - f64::from(expected)).abs();
        let limit = ABS_TOLERANCE + REL_TOLERANCE * f64::from(expected).abs();
        passed &= error <= limit;
        max = max.max(error);
        sum += error;
    }
    Ok(Measurement {
        max_absolute_error: max,
        mean_absolute_error: sum / actual.len() as f64,
        passed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_arithmetic_equals_frozen_fixture() {
        let fixture = fixture();
        assert_eq!(fixture.reference(), fixture.expected());
    }

    #[test]
    fn comparison_checks_finiteness_shape_and_combined_tolerance() {
        assert!(measurement(&[f32::NAN], &[0.]).is_err());
        assert!(measurement(&[f32::INFINITY], &[0.]).is_err());
        assert!(measurement(&[], &[0.]).is_err());
        assert!(measurement(&[0.0000099], &[0.]).unwrap().passed);
        assert!(!measurement(&[0.0000101], &[0.]).unwrap().passed);
        assert!(measurement(&[1.000109], &[1.]).unwrap().passed);
        assert!(!measurement(&[1.000111], &[1.]).unwrap().passed);
    }

    #[test]
    fn shared_schedule_runs_cold_warmups_then_warmed_measurements() {
        let mut calls = 0;
        let candidate = run_trials("burn-cubecl-cuda", "13.5", || {
            calls += 1;
            Ok(Step {
                synchronized_step_ns: calls,
                values: fixture().expected(),
            })
        })
        .unwrap();
        assert_eq!(calls, 14);
        assert_eq!(candidate.cold.synchronized_step_ns, 1);
        assert_eq!(candidate.warmup_count, 3);
        assert_eq!(
            candidate
                .warmed
                .iter()
                .map(|step| step.synchronized_step_ns)
                .collect::<Vec<_>>(),
            (5..=14).collect::<Vec<_>>()
        );
    }
}
