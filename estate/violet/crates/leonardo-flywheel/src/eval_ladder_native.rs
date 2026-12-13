//! Native `BarbBurnNative` execution backend (`--eval-prompts` batch & `--metron-stdio` IPC)
//! for Study X-46 evaluation ladder runs.
#![forbid(unsafe_code)]

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use leonardo_lexical::b0_lexical::FrozenDraft;
use leonardo_lexical::x45_study::X45StudyPromptsDoc;

use crate::eval_ladder_backends::{BackendRunArtifacts, verify_opt_sha, write_drafts_artifact};
use crate::eval_ladder_parse::{parse_burn_batch_payload, parse_burn_reply};
use crate::eval_ladder_report::build_metron_cognitive_request;
use crate::sys_metrics::{
    current_cgroup_dir, sample_dmem_bytes, sample_proc_rss_bytes, wait_vram_zero,
};

#[allow(clippy::too_many_arguments)]
pub fn run_barb_burn_native(
    arm_id: &str,
    free_form: bool,
    doc: &X45StudyPromptsDoc,
    prompts_path: &Path,
    out_dir: &Path,
    suffix: &str,
    binary: &str,
    binary_sha256: Option<&str>,
    backend_mode: &str,
    accelerator: &str,
    slab_path: Option<&str>,
    slab_sha256: Option<&str>,
    deliberation_steps: Option<usize>,
    use_metron_stdio: bool,
    extra_args: &[String],
) -> Result<BackendRunArtifacts> {
    let bin_p = Path::new(binary);
    let _ = verify_opt_sha(bin_p, binary_sha256, "barb-infer")?;
    if let Some(sp) = slab_path {
        let _ = verify_opt_sha(Path::new(sp), slab_sha256, "barb-slab")?;
    }
    let cg = current_cgroup_dir();
    let mode = if free_form { "free" } else { "constrained" };
    let (mut peak_vram, mut peak_ram) = (sample_dmem_bytes(cg.as_deref()), 0u64);

    let drafts = if use_metron_stdio {
        run_metron_stdio(
            bin_p,
            arm_id,
            mode,
            doc,
            backend_mode,
            accelerator,
            slab_path,
            deliberation_steps,
            extra_args,
            cg.as_deref(),
            &mut peak_vram,
            &mut peak_ram,
        )?
    } else {
        run_eval_prompts_batch(
            bin_p,
            arm_id,
            mode,
            doc,
            prompts_path,
            out_dir,
            suffix,
            backend_mode,
            accelerator,
            slab_path,
            deliberation_steps,
            extra_args,
            cg.as_deref(),
            &mut peak_vram,
        )?
    };
    let final_vram = wait_vram_zero(cg.as_deref(), Duration::from_secs(4));
    write_drafts_artifact(
        out_dir, arm_id, suffix, doc, mode, drafts, peak_vram, peak_ram, final_vram, false, None,
    )
}

fn configure_cuda_toolkit_env(cmd: &mut Command) {
    let candidates = [
        std::env::var("CUDA_PATH").ok(),
        std::env::var("CUDA_HOME").ok(),
        std::env::var("HOME")
            .ok()
            .map(|h| format!("{h}/.cache/violet/cuda-13.5")),
    ];
    let Some(tk) = candidates.into_iter().flatten().find(|dir| {
        !dir.trim().is_empty()
            && Path::new(dir)
                .join("nvvm/libdevice/libdevice.10.bc")
                .is_file()
    }) else {
        return;
    };
    cmd.env("CUDA_PATH", &tk);
    let mut ld = format!("{tk}/lib64:{tk}/nvvm/lib64");
    if let Ok(prev) = std::env::var("LD_LIBRARY_PATH")
        && !prev.trim().is_empty()
    {
        ld.push(':');
        ld.push_str(&prev);
    }
    cmd.env("LD_LIBRARY_PATH", ld);
    if std::env::var_os("CUDARC_CUDA_VERSION").is_none() {
        cmd.env("CUDARC_CUDA_VERSION", "13040");
    }
}

#[allow(clippy::too_many_arguments)]
fn run_metron_stdio(
    bin_p: &Path,
    arm_id: &str,
    mode: &str,
    doc: &X45StudyPromptsDoc,
    backend_mode: &str,
    accelerator: &str,
    slab_path: Option<&str>,
    deliberation_steps: Option<usize>,
    extra_args: &[String],
    cg: Option<&Path>,
    peak_vram: &mut u64,
    peak_ram: &mut u64,
) -> Result<Vec<FrozenDraft>> {
    let mut cmd = Command::new(bin_p);
    configure_cuda_toolkit_env(&mut cmd);
    cmd.args([
        "--backend",
        backend_mode,
        "--accelerator",
        accelerator,
        "--metron-stdio",
    ]);
    if let Some(sp) = slab_path {
        cmd.args(["--slab", sp]);
    }
    if let Some(k) = deliberation_steps {
        cmd.args(["--deliberation-steps", &k.to_string()]);
    }
    cmd.env("METRON_CORRELATION_ID", format!("x46-{arm_id}"))
        .args(extra_args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped());
    let mut child = cmd
        .spawn()
        .with_context(|| format!("spawning {}", bin_p.display()))?;
    let mut stdin = child.stdin.take().context("barb-infer stdin")?;
    let mut reader = BufReader::new(child.stdout.take().context("barb-infer stdout")?);
    let mut out_drafts = Vec::with_capacity(doc.cases.len());
    let exp_domain = if mode == "free" || doc.subset.starts_with("sansio") {
        "rust"
    } else {
        "formal_constraint"
    };
    let reserved_out = if mode == "free" { 512 } else { 256 };
    for (idx, case) in doc.cases.iter().enumerate() {
        let req = build_metron_cognitive_request(
            format!("x46-{arm_id}-{idx}"),
            exp_domain,
            format!(
                "{}\n\n{}",
                doc.system_prompts[&case.domain], case.user_prompt
            ),
            deliberation_steps,
            reserved_out,
        );
        let t0 = Instant::now();
        writeln!(stdin, "{}", serde_json::to_string(&req)?)?;
        stdin.flush()?;
        let mut line = String::new();
        let n = reader.read_line(&mut line)?;
        let wall_ms = t0.elapsed().as_secs_f64() * 1000.0;
        *peak_vram = (*peak_vram).max(sample_dmem_bytes(cg));
        *peak_ram = (*peak_ram).max(sample_proc_rss_bytes(child.id()));
        out_drafts.push(parse_burn_reply(
            &case.cluster_id,
            arm_id,
            mode,
            if n == 0 { "" } else { line.trim() },
            wall_ms,
        ));
    }
    drop(stdin);
    let st = child.wait()?;
    if !st.success() {
        bail!("barb-infer --metron-stdio exited {st}");
    }
    Ok(out_drafts)
}

#[allow(clippy::too_many_arguments)]
fn run_eval_prompts_batch(
    bin_p: &Path,
    arm_id: &str,
    mode: &str,
    doc: &X45StudyPromptsDoc,
    prompts_path: &Path,
    out_dir: &Path,
    suffix: &str,
    backend_mode: &str,
    accelerator: &str,
    slab_path: Option<&str>,
    deliberation_steps: Option<usize>,
    extra_args: &[String],
    cg: Option<&Path>,
    peak_vram: &mut u64,
) -> Result<Vec<FrozenDraft>> {
    let raw_out = out_dir.join(format!("burn_raw_{arm_id}_{suffix}.json"));
    let mut cmd = Command::new(bin_p);
    configure_cuda_toolkit_env(&mut cmd);
    cmd.args([
        "--backend",
        backend_mode,
        "--accelerator",
        accelerator,
        "--eval-prompts",
        &prompts_path.display().to_string(),
        "--out",
        &raw_out.display().to_string(),
    ]);
    if let Some(sp) = slab_path {
        cmd.args(["--slab", sp]);
    }
    if let Some(k) = deliberation_steps {
        cmd.args(["--deliberation-steps", &k.to_string()]);
    }
    if accelerator.eq_ignore_ascii_case("blade")
        || accelerator.eq_ignore_ascii_case("fedora-blade")
        || accelerator.eq_ignore_ascii_case("cpu")
    {
        cmd.arg("--allow-local-holdout");
    }
    cmd.args(extra_args);
    let t0 = Instant::now();
    let out = cmd
        .output()
        .with_context(|| format!("spawning {}", bin_p.display()))?;
    let wall_ms = t0.elapsed().as_secs_f64() * 1000.0;
    *peak_vram = (*peak_vram).max(sample_dmem_bytes(cg));
    if !out.status.success() {
        bail!(
            "barb-infer --eval-prompts failed ({}): {}",
            out.status,
            String::from_utf8_lossy(&out.stderr)
        );
    }
    let payload = if raw_out.is_file() {
        fs::read_to_string(&raw_out)?
    } else {
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    parse_burn_batch_payload(&payload, doc, arm_id, mode, wall_ms)
}
