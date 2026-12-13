use std::{collections::BTreeMap, env, fs};
use violet_x01_reference::{
    ABS_TOLERANCE, Candidate, Measurement, REL_TOLERANCE, Result, Step, Values, fixture,
    measurement, sections, validate_candidate,
};

fn compare(burn_path: &str, candle_path: &str) -> Result<bool> {
    let fixture = fixture();
    let reference = fixture.reference();
    if fixture.expected() != reference {
        return Err("computed CPU reference disagrees with frozen fixture".into());
    }

    let mut candidates = Vec::new();
    for (backend, path) in [
        ("burn-cubecl-cuda", burn_path),
        ("candle-cuda", candle_path),
    ] {
        let data = fs::read(path)?;
        let candidate: Candidate = serde_json::from_slice(&data)?;
        validate_candidate(&candidate, backend)?;
        candidates.push(candidate);
    }
    if candidates[0].toolkit != candidates[1].toolkit {
        return Err("candidate outputs must use the same CUDA toolkit".into());
    }

    let mut passed = true;
    let mut comparisons = BTreeMap::new();
    for candidate in &candidates {
        let cold = parity(&candidate.cold, &reference)?;
        let warmed = candidate
            .warmed
            .iter()
            .map(|step| parity(step, &reference))
            .collect::<Result<Vec<_>>>()?;
        let cold_passed = cold.values().all(|row| row.passed);
        let warmed_passed = warmed
            .iter()
            .all(|trial| trial.values().all(|row| row.passed));
        passed &= cold_passed && warmed_passed;
        comparisons.insert(
            candidate.backend.as_str(),
            serde_json::json!({
                "cold_passed": cold_passed,
                "warmed_passed": warmed_passed,
                "cold": cold,
                "warmed": warmed,
            }),
        );
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({
            "fixture": candidates[0].fixture,
            "toolkit": candidates[0].toolkit,
            "protocol": candidates[0].protocol,
            "tolerance": {"absolute": ABS_TOLERANCE, "relative": REL_TOLERANCE},
            "passed": passed,
            "against_cpu_reference": comparisons,
        }))?
    );
    Ok(passed)
}

fn parity(step: &Step, reference: &Values) -> Result<BTreeMap<&'static str, Measurement>> {
    sections(&step.values, reference)
        .into_iter()
        .map(|(name, actual, expected)| Ok((name, measurement(actual, expected)?)))
        .collect()
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    match args.as_slice() {
        [mode] if mode == "reference" => {
            let fixture = fixture();
            let values = fixture.reference();
            if values != fixture.expected() {
                return Err("computed CPU reference disagrees with frozen fixture".into());
            }
            println!("{}", serde_json::to_string_pretty(&values)?);
            Ok(())
        }
        [mode, burn, candle] if mode == "compare" => {
            if compare(burn, candle)? {
                Ok(())
            } else {
                Err("numerical parity failed".into())
            }
        }
        _ => Err("usage: violet-x01-reference reference | compare BURN.json CANDLE.json".into()),
    }
}
