use std::{fs, path::PathBuf, process::Command};
use violet_x01_reference::{Candidate, FIXTURE_ID, Step, fixture, run_trials};

struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn compare_checks_full_pair_against_reference() {
    let dir = TempDir(std::env::temp_dir().join(format!("violet-x01-test-{}", std::process::id())));
    fs::create_dir(&dir.0).unwrap();
    let burn_path = dir.0.join("burn.json");
    let candle_path = dir.0.join("candle.json");
    let reference = fixture();
    let mut candidate = run_trials("burn-cubecl-cuda", "13.5", || {
        Ok(Step {
            synchronized_step_ns: 1,
            values: reference.expected(),
        })
    })
    .unwrap();
    assert_eq!(candidate.fixture, FIXTURE_ID);
    fs::write(&burn_path, serde_json::to_vec(&candidate).unwrap()).unwrap();
    candidate.backend = "candle-cuda".into();
    let compare = |candle: &Candidate| {
        fs::write(&candle_path, serde_json::to_vec(candle).unwrap()).unwrap();
        Command::new(env!("CARGO_BIN_EXE_violet-x01-reference"))
            .arg("compare")
            .arg(&burn_path)
            .arg(&candle_path)
            .output()
            .unwrap()
    };
    let passed = compare(&candidate);
    assert!(passed.status.success());
    let report: serde_json::Value = serde_json::from_slice(&passed.stdout).unwrap();
    assert_eq!(
        report["against_cpu_reference"]["candle-cuda"]["cold"]["loss"]["max_absolute_error"],
        0.
    );

    candidate.warmed.last_mut().unwrap().values.gradient[2] += 0.001;
    let failed = compare(&candidate);
    assert!(!failed.status.success());
    let report: serde_json::Value = serde_json::from_slice(&failed.stdout).unwrap();
    assert_eq!(
        report["against_cpu_reference"]["candle-cuda"]["cold_passed"],
        true
    );
    assert_eq!(
        report["against_cpu_reference"]["candle-cuda"]["warmed_passed"],
        false
    );
    candidate.warmed.last_mut().unwrap().values = reference.expected();
    candidate.toolkit = "13.4.3".into();
    assert!(!compare(&candidate).status.success());
    candidate.toolkit = "13.5".into();
    candidate.dtype = "bf16".into();
    assert!(!compare(&candidate).status.success());
}
