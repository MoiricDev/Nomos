use green_reconciler::cli_secrets::SecretsSubcommand;
use secrets::Zeroizing;
use secrets::policy::{
    CLUSTER_SECRETS, DeliveryMode, NodeRole, fabric_token_names, spec_by_name,
    validate_disjoint_fabrico11y,
};
use secrets::sync_plan::{SyncStep, build_sync_plan, evaluate_audit};
use secrets::transport::{
    MeshSshConfig, execute_sync_step, probe_node_audit, verify_vtpm2_binding_smoke,
};
use secrets::vault::{LocalVault, default_state_dir, default_vault_dir, generate_hex_token_32b};
use std::io::Read;
use std::path::Path;
use std::process::ExitCode;

pub fn run_secrets(cmd: SecretsSubcommand) -> ExitCode {
    match dispatch(cmd) {
        Ok(code) => code,
        Err(err) => {
            eprintln!("secrets error: {err}");
            ExitCode::FAILURE
        }
    }
}

fn dispatch(cmd: SecretsSubcommand) -> Result<ExitCode, String> {
    match cmd {
        SecretsSubcommand::Help => {
            print_secrets_usage();
            Ok(ExitCode::SUCCESS)
        }
        SecretsSubcommand::Init {
            vault_dir,
            import_state_dir,
        } => {
            let dir = default_vault_dir(vault_dir.as_deref().map(Path::new), None)
                .map_err(|e| e.to_string())?;
            let vault = LocalVault::new(&dir);
            let mut report = vault.init().map_err(|e| e.to_string())?;
            if let Some(st) = import_state_dir {
                report.imported = vault
                    .import_from_state_dir(Path::new(&st))
                    .map_err(|e| e.to_string())?;
            }
            println!(
                "Vault ready: {} (identity={}, pub={}, imported={})",
                report.vault_dir.display(),
                if report.created_identity {
                    "created"
                } else {
                    "existing"
                },
                report.recipient_pub,
                if report.imported.is_empty() {
                    "none".to_owned()
                } else {
                    report.imported.join(",")
                }
            );
            Ok(ExitCode::SUCCESS)
        }
        SecretsSubcommand::Status { vault_dir } => {
            let dir = default_vault_dir(vault_dir.as_deref().map(Path::new), None)
                .map_err(|e| e.to_string())?;
            let vault = LocalVault::new(&dir);
            let manifest = vault.read_manifest().map_err(|e| e.to_string())?;
            println!("Vault: {} (v{})", vault.dir().display(), manifest.version);
            println!("Recipient: {}", manifest.recipient_pub);
            for spec in CLUSTER_SECRETS {
                let meta = manifest.entries.iter().find(|e| e.name == spec.name);
                match meta {
                    Some(m) => println!(
                        "  [stored] {:28} len={}B blake3={}.. ts={}",
                        spec.name, m.byte_len, m.blake3_short, m.updated_unix_s
                    ),
                    None => println!("  [unset]  {:28} ({})", spec.name, spec.description),
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        SecretsSubcommand::Set {
            name,
            vault_dir,
            from_file,
            stdin,
        } => {
            let dir = default_vault_dir(vault_dir.as_deref().map(Path::new), None)
                .map_err(|e| e.to_string())?;
            let vault = LocalVault::new(&dir);
            let raw = read_secret_input(from_file.as_deref(), stdin)?;
            let trimmed = strip_trailing_newlines(&raw);
            let meta = vault
                .set_secret(&name, trimmed)
                .map_err(|e| e.to_string())?;
            println!(
                "Encrypted `{}` -> {}.age ({} B, blake3={}..)",
                meta.name,
                vault.dir().join(&meta.name).display(),
                meta.byte_len,
                meta.blake3_short
            );
            Ok(ExitCode::SUCCESS)
        }
        SecretsSubcommand::Sync {
            vault_dir,
            state_dir,
            filter,
            confirm_apply,
        } => run_sync(
            vault_dir.as_deref(),
            state_dir.as_deref(),
            filter.as_deref(),
            confirm_apply,
        ),
        SecretsSubcommand::Rotate {
            target,
            vault_dir,
            state_dir,
            confirm_apply,
        } => run_rotate(
            &target,
            vault_dir.as_deref(),
            state_dir.as_deref(),
            confirm_apply,
        ),
        SecretsSubcommand::Audit {
            state_dir,
            vtpm2_smoke,
            ..
        } => run_audit(state_dir.as_deref(), vtpm2_smoke),
    }
}

fn read_secret_input(from_file: Option<&str>, stdin: bool) -> Result<Zeroizing<Vec<u8>>, String> {
    match (from_file, stdin) {
        (Some(path), false) => {
            let bytes = std::fs::read(path).map_err(|e| format!("read `{path}`: {e}"))?;
            Ok(Zeroizing::new(bytes))
        }
        (None, true) => {
            let mut buf = Zeroizing::new(Vec::new());
            std::io::stdin()
                .read_to_end(&mut buf)
                .map_err(|e| format!("read stdin: {e}"))?;
            Ok(buf)
        }
        (Some(_), true) => Err("specify either --from-file or --stdin, not both".into()),
        (None, false) => {
            Err("specify --from-file <PATH> or --stdin (never pass secrets in argv)".into())
        }
    }
}

fn strip_trailing_newlines(raw: &[u8]) -> &[u8] {
    let mut end = raw.len();
    while end > 0 && matches!(raw[end - 1], b'\n' | b'\r') {
        end -= 1;
    }
    &raw[..end]
}

fn run_sync(
    vault_dir: Option<&str>,
    state_dir: Option<&str>,
    filter: Option<&str>,
    confirm_apply: bool,
) -> Result<ExitCode, String> {
    let vdir = default_vault_dir(vault_dir.map(Path::new), None).map_err(|e| e.to_string())?;
    let vault = LocalVault::new(&vdir);
    let manifest = vault.read_manifest().map_err(|e| e.to_string())?;
    let steps = build_sync_plan(&manifest.entries, filter).map_err(|e| e.to_string())?;
    if steps.is_empty() {
        println!("No matching secrets staged in vault {}.", vdir.display());
        return Ok(ExitCode::SUCCESS);
    }

    // Re-verify FabricO11y tokens remain strictly disjoint before pushing anything.
    let mut fab_digests = Vec::new();
    for name in fabric_token_names() {
        if manifest.entries.iter().any(|e| e.name == name) {
            let d = vault.get_secret_digest(name).map_err(|e| e.to_string())?;
            fab_digests.push((name, d));
        }
    }
    validate_disjoint_fabrico11y(&fab_digests).map_err(|e| e.to_string())?;

    print_sync_plan(&steps);
    if !confirm_apply {
        println!("Dry plan only. Re-run with `--confirm-apply` to seal/sync over wg0.");
        return Ok(ExitCode::SUCCESS);
    }

    let st = default_state_dir(state_dir.map(Path::new)).map_err(|e| e.to_string())?;
    let ssh = MeshSshConfig::from_state_dir(&st);
    for step in &steps {
        let plain = vault
            .get_secret(&step.secret_name)
            .map_err(|e| e.to_string())?;
        let receipt = execute_sync_step(step, &plain, &ssh).map_err(|e| e.to_string())?;
        println!(
            "  [synced] {} -> {} ({})",
            step.secret_name,
            step.role.as_str(),
            receipt.trim()
        );
    }
    Ok(ExitCode::SUCCESS)
}

fn run_rotate(
    target: &str,
    vault_dir: Option<&str>,
    state_dir: Option<&str>,
    confirm_apply: bool,
) -> Result<ExitCode, String> {
    let names: Vec<&'static str> = if target == "fabrico11y" {
        fabric_token_names().to_vec()
    } else {
        let spec = spec_by_name(target).map_err(|e| e.to_string())?;
        if !spec.rotatable {
            return Err(format!(
                "secret `{}` is operator-managed and cannot be auto-rotated",
                spec.name
            ));
        }
        vec![spec.name]
    };
    if !confirm_apply {
        println!("Dry rotation plan for targets: {}", names.join(", "));
        println!(
            "Re-run with `--confirm-apply` to mint 32B tokens in vault and push receiver-first over wg0."
        );
        return Ok(ExitCode::SUCCESS);
    }

    let vdir = default_vault_dir(vault_dir.map(Path::new), None).map_err(|e| e.to_string())?;
    let vault = LocalVault::new(&vdir);
    for name in &names {
        let tok = generate_hex_token_32b().map_err(|e| e.to_string())?;
        let meta = vault
            .set_secret(name, tok.as_bytes())
            .map_err(|e| e.to_string())?;
        println!(
            "  [rotated vault] {} (blake3={}..)",
            meta.name, meta.blake3_short
        );
    }
    if names.len() == 1 {
        return run_sync(vault_dir, state_dir, Some(names[0]), true);
    }
    run_sync(vault_dir, state_dir, None, true)
}

fn run_audit(state_dir: Option<&str>, vtpm2_smoke: bool) -> Result<ExitCode, String> {
    let st = default_state_dir(state_dir.map(Path::new)).map_err(|e| e.to_string())?;
    let ssh = MeshSshConfig::from_state_dir(&st);
    let reports: Vec<_> = NodeRole::ALL_ACTIVE
        .iter()
        .map(|&r| probe_node_audit(r, &ssh))
        .collect();
    let audit = evaluate_audit(reports);
    for node in &audit.nodes {
        println!(
            "Node {:20} wg0={:12} reachable={} tpm2={} startup_script={} sealed={} fabric={} creds={}",
            node.role,
            node.wg0_ip,
            node.reachable,
            node.tpm2_available,
            node.startup_script_present,
            node.sealed_files.len(),
            node.fabric_cred_files.len(),
            node.unit_cred_files.len(),
        );
    }
    for f in &audit.findings {
        println!("  [{:?}] {}: {}", f.severity, f.role, f.message);
    }
    if vtpm2_smoke {
        let smoke = verify_vtpm2_binding_smoke(&ssh).map_err(|e| e.to_string())?;
        println!("  [PASS] {smoke}");
    }
    Ok(if audit.passed {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

fn print_sync_plan(steps: &[SyncStep]) {
    println!("Sync Plan ({} step(s)):", steps.len());
    for (i, s) in steps.iter().enumerate() {
        let mode_desc = match s.delivery {
            DeliveryMode::SystemdCredsTpm2 { dest_path, .. } => format!("host+tpm2 -> {dest_path}"),
            DeliveryMode::RestrictedFile0600 { dest_path, .. } => format!("0600 -> {dest_path}"),
        };
        println!(
            "  {}. [prio={}] {} -> {} ({mode_desc})",
            i + 1,
            s.stage_priority,
            s.secret_name,
            s.role.as_str()
        );
    }
}

pub fn print_secrets_usage() {
    println!("Usage: green-infra secrets <init|status|set|sync|rotate|audit>");
    println!(
        "  init [--vault-dir <DIR>] [--import-state-dir <DIR>]        Initialize local age vault"
    );
    println!(
        "  status [--vault-dir <DIR>]                                 Show stored secret metadata"
    );
    println!(
        "  set <NAME> (--from-file <PATH> | --stdin)                  Encrypt secret into age vault"
    );
    println!(
        "  sync [--filter <NAME>] [--confirm-apply]                   Seal/push vault over wg0"
    );
    println!(
        "  rotate <fabrico11y|NAME> [--confirm-apply]                 Mint & push receiver-first tokens"
    );
    println!(
        "  audit [--state-dir <DIR>] [--vtpm2-smoke]                  Verify vTPM2 & zero-trust modes"
    );
}
