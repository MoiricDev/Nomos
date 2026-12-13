//! System telemetry, SHA-256 helpers, cgroup `dmem.current` VRAM sampling, and free port binding.

use std::fs::{self, File};
use std::io::Read;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use sha2::{Digest, Sha256};

pub const BDF: &str = "00000000:01:00.0";
pub const DMEM_KEY: &str = "nvidia/00000000:01:00.0/vidmem";
pub const MIB: u64 = 1 << 20;

pub fn sha256_bytes(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    format!("{:x}", h.finalize())
}

pub fn sha256_file(path: &Path) -> Result<String> {
    let mut f = File::open(path).with_context(|| format!("opening {}", path.display()))?;
    let mut h = Sha256::new();
    let mut buf = [0u8; 65_536];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(format!("{:x}", h.finalize()))
}

pub fn current_cgroup_dir() -> Option<PathBuf> {
    let text = fs::read_to_string("/proc/self/cgroup").ok()?;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("0::/") {
            return Some(PathBuf::from("/sys/fs/cgroup").join(rest));
        }
    }
    None
}

pub fn sample_dmem_bytes(cg_dir: Option<&Path>) -> u64 {
    let Some(dir) = cg_dir else {
        return 0;
    };
    let Ok(text) = fs::read_to_string(dir.join("dmem.current")) else {
        return 0;
    };
    for line in text.lines() {
        let mut it = line.split_whitespace();
        if let (Some(k), Some(v), None) = (it.next(), it.next(), it.next())
            && k == DMEM_KEY
            && let Ok(bytes) = v.parse::<u64>()
        {
            return bytes;
        }
    }
    0
}

pub fn sample_proc_rss_bytes(pid: u32) -> u64 {
    let Ok(text) = fs::read_to_string(format!("/proc/{pid}/status")) else {
        return 0;
    };
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("VmHWM:")
            && let Some(tok) = rest.split_whitespace().next()
            && let Ok(kb) = tok.parse::<u64>()
        {
            return kb * 1024;
        }
    }
    0
}

pub fn wait_vram_zero(cg_dir: Option<&Path>, timeout: Duration) -> u64 {
    let deadline = Instant::now() + timeout;
    let mut cur = sample_dmem_bytes(cg_dir);
    while cur > 0 && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(50));
        cur = sample_dmem_bytes(cg_dir);
    }
    cur
}

pub fn pick_free_port() -> Result<u16> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).context("binding ephemeral port")?;
    Ok(listener.local_addr()?.port())
}

/// Deterministic xorshift64* PRNG for reproducible LoRA initialization and epoch shuffling.
#[derive(Clone, Debug)]
pub struct Rng64(u64);

impl Rng64 {
    pub fn new(seed: u64) -> Self {
        Self(seed | 1)
    }

    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    pub fn next_f32_uniform(&mut self, bound: f32) -> f32 {
        let u = (self.next_u64() >> 40) as f32 / ((1u64 << 24) as f32);
        (2.0 * u - 1.0) * bound
    }

    pub fn shuffle<T>(&mut self, slice: &mut [T]) {
        for i in (1..slice.len()).rev() {
            let j = (self.next_u64() as usize) % (i + 1);
            slice.swap(i, j);
        }
    }
}
