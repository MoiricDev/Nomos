mod secrets_cmd;

use green_reconciler::cli::{
    ApplyOptions, CliCommand, DiffOptions, EnvSnapshot, PlanOptions, parse_args,
};
use green_reconciler::engine::ReconcilerCore;
use green_reconciler::topology::{build_green_infra_topology, render_dot, render_plan};
use nomos_cloud::CloudSubstrate;
use secrets_cmd::run_secrets;
use shell::gcp_auth::verify_adc;
use shell::moiric_cloud::{
    CloudExecMode, CloudReconcilerExecutor, build_gcp_adapter, moiric_topology_spec,
    render_cloud_plan,
};
use shell::runtime::run_runtime;
use shell::wal::{JsonlFileWal, MemoryWal};
use std::process::ExitCode;
use std::sync::Arc;

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let env = EnvSnapshot {
        quota_project: std::env::var("GREEN_INFRA_QUOTA_PROJECT").ok(),
        impersonate_sa: std::env::var("GREEN_INFRA_IMPERSONATE_SA").ok(),
        vault_dir: std::env::var("GREEN_INFRA_VAULT_DIR").ok(),
    };

    match parse_args(&args, &env) {
        Ok(CliCommand::HelpTopLevel) => {
            print_usage();
            ExitCode::SUCCESS
        }
        Ok(CliCommand::HelpAuthCheck) => {
            println!(
                "Usage: green-infra auth-check [--quota-project <PROJECT_ID>] [--impersonate-sa <SA_EMAIL>]"
            );
            ExitCode::SUCCESS
        }
        Ok(CliCommand::HelpPlan) => {
            println!("Usage: green-infra plan [--project <PROJECT_ID>] [--dot]");
            ExitCode::SUCCESS
        }
        Ok(CliCommand::HelpDiff) => {
            println!(
                "Usage: green-infra diff [--project <PROJECT_ID>] [--impersonate-sa <SA_EMAIL>]"
            );
            ExitCode::SUCCESS
        }
        Ok(CliCommand::HelpApply) => {
            println!(
                "Usage: green-infra apply [--project <PROJECT_ID>] [--impersonate-sa <SA_EMAIL>] [--wal <PATH>] --confirm-apply"
            );
            ExitCode::SUCCESS
        }
        Ok(CliCommand::AuthCheck(config)) => run_auth_check(config).await,
        Ok(CliCommand::Plan(opts)) => run_plan(opts),
        Ok(CliCommand::Diff(opts)) => run_diff(opts).await,
        Ok(CliCommand::Apply(opts)) => run_apply(opts).await,
        Ok(CliCommand::Secrets(sub)) => run_secrets(sub),
        Err(err) => {
            eprintln!("error: {err}");
            print_usage();
            ExitCode::FAILURE
        }
    }
}

async fn run_auth_check(config: green_reconciler::auth::GcpAuthConfig) -> ExitCode {
    match verify_adc(config).await {
        Ok(status) => {
            println!("GCP ADC status: OK");
            println!(
                "  identity_mode:   {}",
                match status.impersonated_principal.as_deref() {
                    Some(sa) => format!("impersonated ({sa})"),
                    None => "direct user/environment ADC".to_owned(),
                }
            );
            println!("  auth_scheme:     {}", status.auth_scheme);
            println!("  token_bytes:     {}", status.token_bytes);
            println!(
                "  quota_project:   {}",
                status.quota_project.as_deref().unwrap_or("<none>")
            );
            println!("  universe_domain: {}", status.universe_domain);
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("GCP ADC check failed: {err}");
            eprintln!(
                "Hint: ensure `gcloud auth application-default login` and `iamcredentials.googleapis.com` are configured."
            );
            ExitCode::FAILURE
        }
    }
}

fn run_plan(opts: PlanOptions) -> ExitCode {
    match build_green_infra_topology(&opts.project_id) {
        Ok(topology) => {
            if opts.dot {
                print!("{}", render_dot(&topology));
            } else {
                print!("{}", render_plan(&topology));
            }
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("topology verification failed: {err}");
            ExitCode::FAILURE
        }
    }
}

async fn run_diff(opts: DiffOptions) -> ExitCode {
    let spec = moiric_topology_spec(&opts.project_id);
    if let Err(err) = spec.validate() {
        eprintln!("topology spec invalid: {err}");
        return ExitCode::FAILURE;
    }
    let adapter = match build_gcp_adapter(&opts.auth) {
        Ok(a) => a,
        Err(err) => {
            eprintln!("GCP adapter init failed: {err}");
            return ExitCode::FAILURE;
        }
    };
    match adapter.plan_topology(&spec).await {
        Ok(plan) => {
            print!("{}", render_cloud_plan(&plan));
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("GCP live diff failed: {err}");
            ExitCode::FAILURE
        }
    }
}

async fn run_apply(opts: ApplyOptions) -> ExitCode {
    if !opts.confirm_apply {
        eprintln!("Refusing to mutate GCP resources without `--confirm-apply`.");
        eprintln!(
            "Run `green-infra diff --project {}` first for a $0.00 read-only drift check.",
            opts.project_id
        );
        return ExitCode::FAILURE;
    }
    let topo = match build_green_infra_topology(&opts.project_id) {
        Ok(t) => t,
        Err(err) => {
            eprintln!("topology error: {err}");
            return ExitCode::FAILURE;
        }
    };
    let adapter = match build_gcp_adapter(&opts.auth) {
        Ok(a) => a,
        Err(err) => {
            eprintln!("GCP adapter init failed: {err}");
            return ExitCode::FAILURE;
        }
    };
    let exec = Arc::new(CloudReconcilerExecutor::live(
        &opts.project_id,
        adapter,
        CloudExecMode::Apply,
    ));
    let core = match ReconcilerCore::new(topo.graph, 4, 1) {
        Ok(c) => c,
        Err(err) => {
            eprintln!("reconciler init failed: {err}");
            return ExitCode::FAILURE;
        }
    };
    let res = match opts.wal_path {
        Some(path) => match JsonlFileWal::open(&path).await {
            Ok(wal) => run_runtime(core, wal, exec).await,
            Err(err) => {
                eprintln!("WAL open failed: {err}");
                return ExitCode::FAILURE;
            }
        },
        None => run_runtime(core, MemoryWal::default(), exec).await,
    };
    match res {
        Ok(report) => {
            let s = report.core.summary();
            println!(
                "Apply finished: {}/{} converged, {} poisoned, {} WAL batches",
                s.converged, s.total, s.poisoned, report.wal_batches_committed
            );
            if s.poisoned == 0 {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Err(err) => {
            eprintln!("apply runtime failed: {err}");
            ExitCode::FAILURE
        }
    }
}

fn print_usage() {
    println!("green-infra — pure-IPv6 GCP + 20 TB Google Drive infrastructure controller");
    println!();
    println!("Commands:");
    println!(
        "  auth-check [--quota-project <PROJECT>] [--impersonate-sa <SA>]   Verify GCP ADC/impersonation"
    );
    println!(
        "  plan [--project <PROJECT>] [--dot]                               Print topological Pure-IPv6 DAG"
    );
    println!(
        "  diff [--project <PROJECT>] [--impersonate-sa <SA>]               Read-only live GCP drift check ($0)"
    );
    println!(
        "  apply [--project <PROJECT>] [--impersonate-sa <SA>] --confirm-apply  Reconcile cluster in GCP"
    );
    println!(
        "  secrets <init|status|set|sync|rotate|audit>                      Manage local age vault & vTPM2 creds"
    );
}
