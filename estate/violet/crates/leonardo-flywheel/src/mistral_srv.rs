//! RAII manager for spawning `mistralrs-v0.9.5`, constrained warmup, chat completions,
//! and guaranteed clean shutdown with `dmem.current == 0` verification.

use std::fs::{self, File};
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

use crate::http_client::{http_get_json, http_post_json};
use crate::sys_metrics::{pick_free_port, sample_dmem_bytes, sample_proc_rss_bytes, wait_vram_zero};

pub struct ChatReply {
    pub raw_output: String,
    pub latency_ms: f64,
    pub prompt_tokens: Option<u64>,
    pub completion_tokens: Option<u64>,
    pub error: Option<String>,
}

pub struct MistralServer {
    child: Child,
    port: u16,
    pub served_model: String,
    pub constrained_style: String,
    pub cold_load_ms: f64,
    pub peak_vram_bytes: u64,
    pub peak_ram_bytes: u64,
    cg_dir: Option<PathBuf>,
    tmp_dir: PathBuf,
}

impl MistralServer {
    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn served_model(&self) -> &str {
        &self.served_model
    }

    pub fn constrained_style(&self) -> &str {
        &self.constrained_style
    }

    #[allow(clippy::too_many_arguments)]
    pub fn start(
        engine_bin: &Path,
        model_dir: &Path,
        gguf_file: Option<&Path>,
        in_situ_quant: Option<&str>,
        from_uqff: Option<&str>,
        kv_tokens: usize,
        cir_schema: &Value,
        log_path: &Path,
        cg_dir: Option<PathBuf>,
    ) -> Result<Self> {
        Self::start_configured(
            engine_bin,
            model_dir,
            gguf_file,
            in_situ_quant,
            from_uqff,
            kv_tokens,
            cir_schema,
            log_path,
            cg_dir,
            1,
            0,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn start_configured(
        engine_bin: &Path,
        model_dir: &Path,
        gguf_file: Option<&Path>,
        in_situ_quant: Option<&str>,
        from_uqff: Option<&str>,
        kv_tokens: usize,
        cir_schema: &Value,
        log_path: &Path,
        cg_dir: Option<PathBuf>,
        max_seqs: usize,
        prefix_cache_n: usize,
    ) -> Result<Self> {
        let port = pick_free_port()?;
        let pid = std::process::id();
        let tmp_dir = log_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join(format!(".x37-srv-{pid}-{port}"));
        if tmp_dir.exists() {
            fs::remove_dir_all(&tmp_dir)?;
        }
        fs::create_dir_all(&tmp_dir)?;

        let serve_dir = if let Some(gguf) = gguf_file {
            let gguf_dir = tmp_dir.join("gguf");
            fs::create_dir_all(&gguf_dir)?;
            let fname = gguf.file_name().context("missing gguf file name")?;
            symlink(gguf, gguf_dir.join(fname))?;
            gguf_dir
        } else {
            model_dir.to_path_buf()
        };

        let paged_section = if from_uqff.is_some() {
            "[paged_attn]\nmode = \"off\"\n".to_string()
        } else {
            format!("[paged_attn]\nmode = \"auto\"\nkv_cache = \"{kv_tokens}tokens\"\n")
        };
        let mut toml = format!(
            "command = \"serve\"\n\
             [server]\n\
             host = \"127.0.0.1\"\n\
             port = {port}\n\
             no_ui = true\n\
             [runtime]\n\
             max_seqs = {max_seqs}\n\
             prefix_cache_n = {prefix_cache_n}\n\
             {paged_section}\
             [[models]]\n\
             model_id = \"{}\"\n",
            serve_dir.display()
        );
        if let Some(gguf) = gguf_file {
            let fname = gguf.file_name().and_then(|s| s.to_str()).context("utf8 gguf name")?;
            toml.push_str(&format!(
                "max_model_len = {kv_tokens}\n\
                 [models.format]\n\
                 quantized_file = \"{fname}\"\n"
            ));
        } else if let Some(uqff) = from_uqff {
            let cfg_val: Value = serde_json::from_str(
                &fs::read_to_string(serve_dir.join("config.json"))
                    .context("reading UQFF config.json for num_hidden_layers")?,
            )?;
            let n_layers = cfg_val
                .get("num_hidden_layers")
                .and_then(|v| v.as_u64())
                .context("UQFF config.json missing num_hidden_layers")?;
            toml.push_str(&format!(
                "dtype = \"f32\"\n\
                 [models.device]\n\
                 device_layers = [\"0:{n_layers}\"]\n\
                 [models.quantization]\n\
                 from_uqff = \"{uqff}\"\n"
            ));
        } else if let Some(isq) = in_situ_quant {
            toml.push_str(&format!(
                "[models.quantization]\n\
                 isq = \"{}\"\n",
                isq.to_ascii_lowercase()
            ));
        }
        let toml_path = tmp_dir.join("mistral.toml");
        fs::write(&toml_path, toml)?;

        let log_f = File::create(log_path).with_context(|| format!("creating {}", log_path.display()))?;
        let log_err = log_f.try_clone()?;
        let child = Command::new(engine_bin)
            .args(["--seed", "42", "--token-source", "none", "from-config", "--file"])
            .arg(&toml_path)
            .env("HF_HUB_OFFLINE", "1")
            .env("TRANSFORMERS_OFFLINE", "1")
            .stdout(Stdio::from(log_f))
            .stderr(Stdio::from(log_err))
            .spawn()
            .with_context(|| format!("spawning {}", engine_bin.display()))?;

        let mut srv = Self {
            child,
            port,
            served_model: "model".into(),
            constrained_style: "response_format".into(),
            cold_load_ms: 0.0,
            peak_vram_bytes: 0,
            peak_ram_bytes: 0,
            cg_dir,
            tmp_dir,
        };
        srv.wait_ready(Duration::from_secs(120))?;
        srv.warmup_constrained(cir_schema)?;
        Ok(srv)
    }

    pub fn update_peaks(&mut self) {
        self.peak_vram_bytes = self
            .peak_vram_bytes
            .max(sample_dmem_bytes(self.cg_dir.as_deref()));
        self.peak_ram_bytes = self
            .peak_ram_bytes
            .max(sample_proc_rss_bytes(self.child.id()));
    }

    fn wait_ready(&mut self, timeout: Duration) -> Result<()> {
        let t0 = Instant::now();
        let deadline = t0 + timeout;
        while Instant::now() < deadline {
            if let Some(st) = self.child.try_wait()? {
                bail!("mistralrs server exited early with status {st}");
            }
            if let Ok((200, Ok(val))) = http_get_json(self.port, "/v1/models", Duration::from_secs(2)) {
                if let Some(id) = val
                    .get("data")
                    .and_then(|d| d.as_array())
                    .and_then(|a| a.first())
                    .and_then(|m| m.get("id"))
                    .and_then(|s| s.as_str())
                {
                    self.served_model = id.to_string();
                }
                self.cold_load_ms = (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;
                self.update_peaks();
                return Ok(());
            }
            thread::sleep(Duration::from_millis(150));
        }
        bail!("mistralrs server did not become ready within {}s", timeout.as_secs())
    }

    fn warmup_constrained(&mut self, cir_schema: &Value) -> Result<()> {
        let base_msgs = json!([
            {"role": "system", "content": "Output valid JSON."},
            {"role": "user", "content": "Return status abstain_ambiguous with empty lists."}
        ]);
        let req1 = json!({
            "model": self.served_model,
            "messages": base_msgs,
            "temperature": 0.0,
            "max_tokens": 32,
            "seed": 42,
            "response_format": {
                "type": "json_schema",
                "json_schema": {"name": "cir_proposal", "schema": cir_schema}
            }
        });
        let c1 = http_post_json(self.port, "/v1/chat/completions", &req1, Duration::from_secs(30))
            .map(|(c, _)| c)
            .unwrap_or(0);
        if c1 == 200 {
            self.constrained_style = "response_format".into();
            self.update_peaks();
            return Ok(());
        }
        let req2 = json!({
            "model": self.served_model,
            "messages": base_msgs,
            "temperature": 0.0,
            "max_tokens": 32,
            "seed": 42,
            "grammar": {"type": "json_schema", "value": cir_schema}
        });
        let c2 = http_post_json(self.port, "/v1/chat/completions", &req2, Duration::from_secs(30))
            .map(|(c, _)| c)
            .unwrap_or(0);
        if c2 == 200 {
            self.constrained_style = "grammar".into();
            self.update_peaks();
            return Ok(());
        }
        bail!("mistralrs constrained warmup failed (response_format={c1}, grammar={c2})")
    }

    pub fn complete_constrained(&mut self, messages: &[Value], cir_schema: &Value) -> ChatReply {
        let mut payload = json!({
            "model": self.served_model,
            "messages": messages,
            "temperature": 0.0,
            "max_tokens": 180,
            "seed": 42,
        });
        if self.constrained_style == "response_format" {
            payload["response_format"] = json!({
                "type": "json_schema",
                "json_schema": {"name": "cir_proposal", "schema": cir_schema}
            });
        } else {
            payload["grammar"] = json!({"type": "json_schema", "value": cir_schema});
        }

        let t0 = Instant::now();
        let res = http_post_json(self.port, "/v1/chat/completions", &payload, Duration::from_secs(25));
        let lat_ms = t0.elapsed().as_secs_f64() * 1000.0;
        self.update_peaks();
        crate::x41_srv::parse_http_chat_reply(res, lat_ms)
    }

    pub fn shutdown(mut self) -> u64 {
        self.stop_inner();
        wait_vram_zero(self.cg_dir.as_deref(), Duration::from_secs(4))
    }

    fn stop_inner(&mut self) {
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        let _ = fs::remove_dir_all(&self.tmp_dir);
    }
}

impl Drop for MistralServer {
    fn drop(&mut self) {
        self.stop_inner();
        let _ = wait_vram_zero(self.cg_dir.as_deref(), Duration::from_secs(3));
    }
}
