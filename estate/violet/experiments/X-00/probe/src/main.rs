mod gpu;
mod policy;

use policy::{Gate, Outcome, emit};
use serde_json::json;
use std::fs::File;
use std::io::Read;
use std::path::PathBuf;

fn main() {
    if let Err(error) = execute() {
        emit(json!({"event": "refused", "reason": error.to_string()}));
        std::process::exit(1);
    }
}

fn execute() -> Outcome<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [backend, cubin] = args.as_slice() else {
        return Err("usage: violet-gpu-probe <sync|pool> <sm86.cubin>".into());
    };
    let backend = gpu::Backend::parse(backend.to_str().ok_or("invalid backend")?)?;
    let gate = Gate::from_env()?;
    let matched: Option<usize> = std::env::var("VIOLET_GPU_MATCH_BYTES")
        .ok()
        .map(|bytes| bytes.parse())
        .transpose()?;
    if (gate.hard_mib == 768) != matched.is_some() {
        return Err("a replay request is required only for the 768 MiB control".into());
    }
    let cubin = PathBuf::from(cubin);
    let mut header = [0; 64];
    File::open(&cubin)?.read_exact(&mut header)?;
    let elf64_little_endian = b"\x7fELF\x02\x01\x01";
    if &header[..7] != elf64_little_endian || header[16..20] != [2, 0, 190, 0] {
        return Err("AOT workload must be an executable CUDA ELF cubin".into());
    }
    emit(
        json!({"event": "start", "schema": 1, "backend": backend.name(), "hard_mib": gate.hard_mib,
        "pid": std::process::id(), "qualification_profile": gate.profile}),
    );
    gpu::run(&gate, backend, &cubin, matched)?;
    emit(json!({"event": "passed"}));
    Ok(())
}
