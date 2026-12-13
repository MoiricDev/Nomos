use candle_core::Device;
use serde::Deserialize;
use serde_json::json;
use std::error::Error;
use std::io::Read;
use std::time::Instant;

mod editing;
mod network;
mod planning;

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const OBSERVATIONS: usize = 8;
const ACTIONS: usize = 3;
const MAX_HORIZON: usize = 10;
const MAX_INPUT_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    schema: u32,
    seed: u64,
    epochs: usize,
    batch_size: usize,
    data_sha256: String,
    workload: Workload,
}

#[derive(Deserialize)]
#[serde(tag = "study", rename_all = "snake_case", deny_unknown_fields)]
enum Workload {
    Planning(planning::Workload),
    RepairPlanning(planning::Workload),
    Editing(editing::Workload),
}

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
struct World {
    mechanism: usize,
    capacity: usize,
}

impl World {
    fn check(self) -> Result<()> {
        if self.mechanism >= 3 || !(1..OBSERVATIONS).contains(&self.capacity) {
            return Err("unknown mechanism or capacity".into());
        }
        Ok(())
    }

    fn context(self) -> [f32; 4] {
        let mut values = [0.; 4];
        values[self.mechanism] = 1.;
        values[3] = self.capacity as f32 / (OBSERVATIONS - 1) as f32;
        values
    }

    fn check_actions(self, actions: &[usize]) -> Result<()> {
        if actions.is_empty()
            || actions.len() > MAX_HORIZON
            || actions.iter().any(|&a| a >= ACTIONS)
        {
            return Err("invalid action program".into());
        }
        Ok(())
    }

    fn check_observations(self, observations: &[usize]) -> Result<()> {
        if observations.is_empty() || observations.iter().any(|&v| v > self.capacity) {
            return Err("invalid world observation".into());
        }
        Ok(())
    }
}

fn select_device() -> Result<Device> {
    let Ok(uuid) = std::env::var("VIOLET_GPU_UUID") else {
        return Ok(Device::Cpu);
    };
    #[cfg(feature = "cuda")]
    {
        if !uuid.starts_with("GPU-") || std::env::var("CUDA_VISIBLE_DEVICES")? != uuid {
            return Err("CUDA device not bound to the Violet GPU worker".into());
        }
        candle_core::cuda::set_gemm_reduced_precision_f32(false);
        let device = Device::new_cuda(0)?;
        if device.is_cuda() {
            return Ok(device);
        }
        Err("Candle CUDA initialization returned another backend".into())
    }
    #[cfg(not(feature = "cuda"))]
    {
        let _ = uuid;
        Err("GPU worker requires a CUDA-enabled executable".into())
    }
}

fn main() -> Result<()> {
    let mut arguments = std::env::args_os().skip(1);
    let path = arguments
        .next()
        .ok_or("usage: violet-model-study CONFIG.json [--compare-release-schedules]")?;
    let compare_release_schedules = match arguments.next() {
        None => false,
        Some(flag) if flag == "--compare-release-schedules" && arguments.next().is_none() => true,
        _ => return Err("expected one study configuration and at most one study flag".into()),
    };
    let mut data = Vec::new();
    std::fs::File::open(path)?
        .take(MAX_INPUT_BYTES + 1)
        .read_to_end(&mut data)?;
    if data.len() as u64 > MAX_INPUT_BYTES {
        return Err("study configuration exceeds 8 MiB".into());
    }
    let config: Config = serde_json::from_slice(&data)?;
    if config.schema != 1
        || !(1..=64).contains(&config.epochs)
        || !(1..=128).contains(&config.batch_size)
        || config.data_sha256.len() != 64
        || !config
            .data_sha256
            .bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    {
        return Err("unsupported study configuration".into());
    }
    let device = select_device()?;
    let start = Instant::now();
    let results = match &config.workload {
        Workload::Planning(_) | Workload::RepairPlanning(_) if compare_release_schedules => {
            return Err("release schedules require a masked editing configuration".into());
        }
        Workload::Planning(workload) => planning::evaluate(workload, &config, &device, false)?,
        Workload::RepairPlanning(workload) => planning::evaluate(workload, &config, &device, true)?,
        Workload::Editing(workload) => {
            editing::evaluate(workload, &config, &device, compare_release_schedules)?
        }
    };
    device.synchronize()?;
    let result = json!({
        "schema": 1, "seed": config.seed, "data_sha256": config.data_sha256,
        "device": if device.is_cuda() { "candle-cuda" } else { "candle-cpu" },
        "elapsed_ns": u64::try_from(start.elapsed().as_nanos())?,
        "result": results,
    });
    serde_json::to_writer(std::io::stdout().lock(), &result)?;
    println!();
    Ok(())
}
