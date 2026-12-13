//! Pure-Rust rootless `youki` CUDA 13.0 cross-builder (`0 CU`) for Colab Ubuntu 24.04 binaries,
//! with pre-flight `readelf` ABI gate (`GLIBC <= 2.39`, `GLIBCXX <= 3.4.33`, `CXXABI <= 1.3.15`).

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use sha2::{Digest, Sha256};

use crate::boundaries::repo_root;

const DEFAULT_BUNDLE: &str = "/data/oci-bundles/cuda13-ubuntu2404";
const MAX_GLIBC: (u32, u32) = (2, 39);
const MAX_GLIBCXX: (u32, u32, u32) = (3, 4, 33);
const MAX_CXXABI: (u32, u32, u32) = (1, 3, 15);

struct YoukiGuard {
    youki_root: PathBuf,
    container_id: String,
    work_dir: PathBuf,
}

impl Drop for YoukiGuard {
    fn drop(&mut self) {
        let _ = Command::new("youki")
            .args(["--root", &self.youki_root.to_string_lossy(), "delete", "-f", &self.container_id])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let _ = fs::remove_dir_all(&self.work_dir);
    }
}

pub fn run(
    package: &str,
    features: &str,
    compute_cap: &str,
    bundle: Option<&Path>,
    out_path: &Path,
    jobs: Option<usize>,
) -> Result<(), String> {
    let t0 = Instant::now();
    let ws_root = repo_root()?;
    let bundle_dir = bundle.unwrap_or_else(|| Path::new(DEFAULT_BUNDLE));
    if !bundle_dir.join("rootfs").is_dir() || !bundle_dir.join("config.json").is_file() {
        return Err(format!("OCI bundle {} missing rootfs/ or config.json", bundle_dir.display()));
    }

    let home = PathBuf::from(std::env::var("HOME").map_err(|_| "HOME is not set")?);
    let rustup_home = std::env::var("RUSTUP_HOME").map(PathBuf::from).unwrap_or_else(|_| home.join(".rustup"));
    let toolchain_rel = resolve_toolchain_rel(&rustup_home)?;
    let cargo_bin = format!("/rustup/{toolchain_rel}/bin/cargo");

    let target_root = PathBuf::from(
        std::env::var("CARGO_TARGET_DIR").unwrap_or_else(|_| "/data/cargo-target".to_string()),
    );
    let host_target = target_root.join(format!("violet-colab-cuda13-sm{compute_cap}"));
    let isolated_cargo = target_root.join("violet-isolated-cargo-home");
    let cargo_registry = home.join(".cargo/registry");
    let cargo_git = home.join(".cargo/git");
    for d in [&host_target, &isolated_cargo, &isolated_cargo.join("registry"), &isolated_cargo.join("git"), &cargo_registry, &cargo_git] {
        fs::create_dir_all(d).map_err(|e| format!("mkdir {}: {e}", d.display()))?;
    }

    let (uid, gid) = (id_u("-u")?, id_u("-g")?);
    let jobs = jobs.unwrap_or_else(|| std::thread::available_parallelism().map(|n| n.get()).unwrap_or(8).min(8));
    let nonce = format!(
        "{}-{}",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0)
    );
    let container_id = format!("violet-colab-{package}-{nonce}");
    let tmp_base = std::env::var("TMPDIR").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from("/data/tmp"));
    let work_dir = tmp_base.join(format!("violet-youki-{nonce}"));
    let container_tmp = work_dir.join("tmp");
    fs::create_dir_all(&container_tmp).map_err(|e| e.to_string())?;
    fs::set_permissions(&work_dir, fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())?;
    fs::set_permissions(&container_tmp, fs::Permissions::from_mode(0o1777)).map_err(|e| e.to_string())?;

    let youki_root = PathBuf::from(format!("/run/user/{uid}/youki"));
    fs::create_dir_all(&youki_root).map_err(|e| e.to_string())?;
    let _guard = YoukiGuard { youki_root: youki_root.clone(), container_id: container_id.clone(), work_dir: work_dir.clone() };

    let mut cfg: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(bundle_dir.join("config.json")).map_err(|e| e.to_string())?,
    ).map_err(|e| e.to_string())?;

    let rootfs = bundle_dir.join("rootfs");
    for d in ["work", "target", "cargo", "rustup"] {
        let mp = rootfs.join(d);
        if !mp.exists() { fs::create_dir_all(&mp).map_err(|e| e.to_string())?; }
    }
    let canon_rootfs = rootfs.canonicalize().map_err(|e| e.to_string())?;
    cfg["root"] = serde_json::json!({ "path": canon_rootfs.to_string_lossy(), "readonly": true });

    let mut argv = vec![
        cargo_bin, "build".into(), "--locked".into(), "--offline".into(),
        "--profile".into(), "colab".into(), "--message-format=json-render-diagnostics".into(),
        "-p".into(), package.into(),
    ];
    if !features.trim().is_empty() {
        argv.push("--features".into());
        argv.push(features.trim().into());
    }

    let mut env_vec: Vec<String> = cfg["process"]["env"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str())
        .filter(|s| matches!(s.split('=').next().unwrap_or(""), "CUDA_VERSION" | "NV_CUDA_CUDART_VERSION" | "NV_CUDA_LIB_VERSION" | "LIBRARY_PATH" | "LD_LIBRARY_PATH"))
        .map(String::from)
        .collect();
    env_vec.extend([
        format!("PATH=/rustup/{toolchain_rel}/bin:/usr/local/cuda/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin"),
        "RUSTUP_HOME=/rustup".into(),
        "CARGO_HOME=/cargo".into(),
        "CARGO_TARGET_DIR=/target".into(),
        format!("CARGO_BUILD_JOBS={jobs}"),
        "CARGO_INCREMENTAL=1".into(),
        "RUSTFLAGS=-C link-arg=-fuse-ld=mold".into(),
        "HOME=/cargo".into(),
        "TMPDIR=/tmp".into(),
        "CUDA_ROOT=/usr/local/cuda".into(),
        format!("CUDA_COMPUTE_CAP={compute_cap}"),
    ]);
    cfg["process"] = serde_json::json!({
        "terminal": false, "user": { "uid": 0, "gid": 0 }, "args": argv, "env": env_vec, "cwd": "/work",
        "capabilities": { "bounding": [], "effective": [], "inheritable": [], "permitted": [], "ambient": [] },
        "rlimits": [{ "type": "RLIMIT_NOFILE", "hard": 65536, "soft": 65536 }],
        "noNewPrivileges": true
    });

    let mut mounts: Vec<serde_json::Value> = cfg["mounts"].as_array().cloned().unwrap_or_default().into_iter().map(|mut m| {
        if m["destination"].as_str() == Some("/dev/shm") {
            m["options"] = serde_json::json!(["nosuid", "noexec", "nodev", "mode=1777", "size=268435456"]);
        }
        m
    }).collect();
    let mut add_bind = |src: &Path, dst: &str, ro: bool| -> Result<(), String> {
        let canon = src.canonicalize().map_err(|e| format!("canonicalizing {}: {e}", src.display()))?;
        mounts.push(serde_json::json!({
            "destination": dst, "type": "bind", "source": canon.to_string_lossy(),
            "options": ["rbind", if ro { "ro" } else { "rw" }, "nosuid", "nodev"],
        }));
        Ok(())
    };
    add_bind(&ws_root, "/work", false)?;
    add_bind(&host_target, "/target", false)?;
    add_bind(&isolated_cargo, "/cargo", false)?;
    add_bind(&cargo_registry, "/cargo/registry", false)?;
    add_bind(&cargo_git, "/cargo/git", false)?;
    add_bind(&rustup_home, "/rustup", true)?;
    add_bind(&container_tmp, "/tmp", false)?;
    cfg["mounts"] = serde_json::Value::Array(mounts);
    cfg["linux"]["uidMappings"] = serde_json::json!([{"containerID": 0, "hostID": uid, "size": 1}]);
    cfg["linux"]["gidMappings"] = serde_json::json!([{"containerID": 0, "hostID": gid, "size": 1}]);
    cfg["linux"]["cgroupsPath"] = serde_json::Value::String(format!("user.slice:youki:{container_id}"));
    fs::write(work_dir.join("config.json"), serde_json::to_string_pretty(&cfg).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;

    eprintln!("==> [xtask colab-build] rootless youki CUDA 13.0: pkg={package} features={features} sm_{compute_cap} jobs={jobs} (0 CU)");
    let mut child = Command::new("youki")
        .args(["--root", &youki_root.to_string_lossy(), "--systemd-cgroup", "run", "--bundle"])
        .arg(&work_dir).arg(&container_id)
        .stdout(Stdio::piped()).stderr(Stdio::inherit())
        .spawn().map_err(|e| format!("spawning youki: {e}"))?;
    let mut stdout_buf = Vec::new();
    if let Some(mut out) = child.stdout.take() { out.read_to_end(&mut stdout_buf).map_err(|e| e.to_string())?; }
    let st = child.wait().map_err(|e| e.to_string())?;
    if !st.success() { return Err(format!("youki build failed with {st}")); }

    let built_bin = parse_exe(&stdout_buf, package, &host_target)?;
    verify_colab_elf(&built_bin)?;
    if let Some(parent) = out_path.parent() { fs::create_dir_all(parent).map_err(|e| e.to_string())?; }
    fs::copy(&built_bin, out_path).map_err(|e| format!("copying to {}: {e}", out_path.display()))?;
    fs::set_permissions(out_path, fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
    let sha = sha256_file(out_path)?;
    let bytes = fs::metadata(out_path).map_err(|e| e.to_string())?.len();
    println!("colab-build OK ({:.1}s, 0 CU): {} ({:.2} MiB, sha256={sha})", t0.elapsed().as_secs_f64(), out_path.display(), bytes as f64 / (1024.0 * 1024.0));
    Ok(())
}

fn id_u(flag: &str) -> Result<u32, String> {
    let out = Command::new("id").arg(flag).output().map_err(|e| e.to_string())?;
    String::from_utf8_lossy(&out.stdout).trim().parse::<u32>().map_err(|e| e.to_string())
}

fn resolve_toolchain_rel(rustup_home: &Path) -> Result<String, String> {
    let out = Command::new("rustup")
        .args(["run", "1.100.1", "rustc", "--print", "sysroot"])
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err("could not resolve the Rust 1.100.1 Colab build sysroot".into());
    }
    let sysroot = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
    let canon_r = rustup_home.canonicalize().unwrap_or_else(|_| rustup_home.to_path_buf());
    let canon_s = sysroot.canonicalize().unwrap_or(sysroot);
    let rel = canon_s.strip_prefix(&canon_r).map_err(|_| format!("sysroot {} not under {}", canon_s.display(), canon_r.display()))?;
    Ok(rel.to_string_lossy().into_owned())
}

fn parse_exe(stdout: &[u8], pkg: &str, host_target: &Path) -> Result<PathBuf, String> {
    let mut found = None;
    for line in String::from_utf8_lossy(stdout).lines() {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(line.trim())
            && v["reason"].as_str() == Some("compiler-artifact")
            && v["target"]["name"].as_str() == Some(pkg)
            && let Some(exe) = v["executable"].as_str()
        {
            found = Some(PathBuf::from(exe));
        }
    }
    let exe = found.ok_or_else(|| format!("cargo did not emit executable for `{pkg}`"))?;
    let mapped = host_target.join(exe.strip_prefix("/target").unwrap_or(&exe));
    if !mapped.is_file() { return Err(format!("built binary missing at {}", mapped.display())); }
    Ok(mapped)
}

fn sha256_file(path: &Path) -> Result<String, String> {
    let mut f = File::open(path).map_err(|e| e.to_string())?;
    let mut h = Sha256::new();
    let mut buf = [0u8; 65_536];
    loop {
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 { break; }
        h.update(&buf[..n]);
    }
    Ok(format!("{:x}", h.finalize()))
}

fn parse_ver(s: &str) -> Option<(u32, u32, u32)> {
    let mut it = s.split('.');
    Some((it.next()?.parse().ok()?, it.next()?.parse().ok()?, it.next().and_then(|p| p.parse().ok()).unwrap_or(0)))
}

fn verify_colab_elf(bin: &Path) -> Result<(), String> {
    let out = Command::new("readelf").args(["-W", "-h", "-l", "-d", "-V"]).arg(bin).output().map_err(|e| e.to_string())?;
    if !out.status.success() { return Err(format!("readelf failed on {}", bin.display())); }
    let text = String::from_utf8_lossy(&out.stdout);
    let (mut elf64, mut x86_64, mut interp) = (false, false, String::new());
    let mut needed = BTreeSet::new();
    let (mut max_g, mut max_cxx, mut max_abi) = ((0, 0), None, None);

    for line in text.lines().map(str::trim) {
        if line.starts_with("Class:") && line.contains("ELF64") { elf64 = true; }
        if line.starts_with("Machine:") && line.contains("X86-64") { x86_64 = true; }
        if let Some(i) = line.find("Requesting program interpreter:") {
            interp = line[i + 31..].trim().trim_matches(|c| c == '[' || c == ']').trim().into();
        }
        if line.contains("(NEEDED)") && let Some((_, r)) = line.split_once("Shared library:") {
            needed.insert(r.trim().trim_matches(|c| c == '[' || c == ']').to_string());
        }
        if (line.contains("(RPATH)") || line.contains("(RUNPATH)"))
            && (line.contains("/home/") || line.contains("/data/") || line.contains("/nix/"))
        {
            return Err(format!("forbidden host RPATH/RUNPATH in ELF: {line}"));
        }
        for tok in line.split_whitespace().map(|t| t.trim_matches(|c| matches!(c, '(' | ')' | ':' | ','))) {
            if let Some(v) = tok.strip_prefix("GLIBC_") && let Some((a, b, _)) = parse_ver(v) && (a, b) > max_g { max_g = (a, b); }
            else if let Some(v) = tok.strip_prefix("GLIBCXX_") && let Some(ver) = parse_ver(v) && max_cxx.is_none_or(|c| ver > c) { max_cxx = Some(ver); }
            else if let Some(v) = tok.strip_prefix("CXXABI_") && let Some(ver) = parse_ver(v) && max_abi.is_none_or(|c| ver > c) { max_abi = Some(ver); }
        }
    }
    if !elf64 || !x86_64 || interp != "/lib64/ld-linux-x86-64.so.2" {
        return Err(format!("invalid ELF header/interpreter: elf64={elf64} x86_64={x86_64} interp={interp}"));
    }
    if max_g == (0, 0) || max_g > MAX_GLIBC { return Err(format!("GLIBC_{}.{} exceeds Colab 2.39 limit", max_g.0, max_g.1)); }
    if let Some(v) = max_cxx && v > MAX_GLIBCXX { return Err(format!("GLIBCXX_{}.{}.{} exceeds 3.4.33", v.0, v.1, v.2)); }
    if let Some(v) = max_abi && v > MAX_CXXABI { return Err(format!("CXXABI_{}.{}.{} exceeds 1.3.15", v.0, v.1, v.2)); }
    eprintln!("==> Pre-flight ELF ABI PASS: GLIBC={}.{} (<=2.39) GLIBCXX={:?} CXXABI={:?} DT_NEEDED={:?}", max_g.0, max_g.1, max_cxx, max_abi, needed);
    Ok(())
}
