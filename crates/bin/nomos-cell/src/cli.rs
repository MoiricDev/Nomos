//! The Cell's commands ([cell-commands.md]): `traits`, `trace`, `enforce`,
//! `import`, and `events`. This is wiring: every Assessment is core's,
//! every Plan the transition kernel's, and every Event is recomputed from
//! the journal.
//!
//! [cell-commands.md]: ../../../../docs/formal/cell-commands.md

use std::collections::{BTreeMap, VecDeque};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use nomos_app::driver::JournaledCell;
use nomos_app::kernel::{
    ActionRecord, Canon, Input, KernelSnapshot, Plan, Policy, RunOutcome, step,
};
use nomos_app::nix::converge_generation;
use nomos_app::offload::CacheProxyService;
use nomos_canon::artifact::{Profile, Reader, decode};
use nomos_cloud::CloudAuthConfig;
use nomos_cloud_gcp::{GcpTokenProvider, GcsObjectStore};
use nomos_core::assessment::Report;
use nomos_core::effect::EffectRequest;
use nomos_core::nix::generation::{GenerationSpec, GenerationState, SwitchAction};
use nomos_core::nix::store_path::parse_store_path;
use nomos_core::offload::nar::MAX_PROXY_OBJECT_BYTES;
use nomos_core::plan::{Generation, PlanId};
use nomos_core::resource::ResourceKey;
use nomos_store::EventLog;
use nomos_store_fs::{FileLog, FsContentStore, Replayed, StateLease, inspect_state};
use nomos_substrate::Observe;
use nomos_substrate::nix::GenerationControl;
use nomos_substrate_linux::LinuxHost;
use nomos_substrate_linux::nix::LinuxGenerationControl;
use nomos_substrate_linux::units::Systemd;

use crate::StoreSource;
use crate::render::{self, ERROR};

/// The state directory when none is named.
pub const STATE: &str = "/var/lib/nomos";
/// The Plan's bound, in iterations.
pub const BOUND: u32 = 8;
/// Actions at once.
pub const CAPACITY: usize = 8;
/// Receipt, verification, and settlement timeouts, in nanoseconds.
pub const TIMEOUT: u64 = 300_000_000_000;

const USAGE: &str = "usage: nomos-cell [--state <dir>] <command>
  traits
  trace       --canon <artifact.cbor>
  enforce     --canon <artifact.cbor> [--bundle <dir>]
  import      --bundle <dir>
  events
  cache-proxy --bucket <name> [--prefix <pfx>] [--listen <[::1]:7441>] [--max-bytes <u64>]
  nix-switch  --toplevel <store-path> [--profile <name>] [--action <switch|boot|test|dry-activate>] [--confirm-secs <u64>]
";

/// The parsed command line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Args {
    /// The command.
    pub command: String,
    /// The state directory.
    pub state: PathBuf,
    /// `--canon`.
    pub canon: Option<PathBuf>,
    /// `--bundle`.
    pub bundle: Option<PathBuf>,
    /// `--bucket` (for `cache-proxy`).
    pub bucket: Option<String>,
    /// `--prefix` (for `cache-proxy`).
    pub prefix: String,
    /// `--listen` (for `cache-proxy`, defaults to `[::1]:7441`).
    pub listen: String,
    /// `--max-bytes` (for `cache-proxy`, defaults to `MAX_PROXY_OBJECT_BYTES`).
    pub max_bytes: u64,
    /// `--toplevel` (for `nix-switch`).
    pub toplevel: Option<String>,
    /// `--profile` (for `nix-switch`, defaults to `"system"`).
    pub profile: String,
    /// `--action` (for `nix-switch`, defaults to `SwitchAction::Switch`).
    pub action: SwitchAction,
    /// `--confirm-secs` (for `nix-switch`, defaults to `120`).
    pub confirm_secs: u64,
}

/// Parses the arguments after the program's name.
pub fn parse(args: &[String]) -> Result<Args, String> {
    let mut out = Args {
        command: String::new(),
        state: PathBuf::from(STATE),
        canon: None,
        bundle: None,
        bucket: None,
        prefix: String::new(),
        listen: crate::cache_proxy::DEFAULT_CACHE_PROXY_LISTEN.to_owned(),
        max_bytes: MAX_PROXY_OBJECT_BYTES,
        toplevel: None,
        profile: "system".to_owned(),
        action: SwitchAction::Switch,
        confirm_secs: 120,
    };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut value = |name: &str| {
            it.next()
                .cloned()
                .ok_or_else(|| format!("{name} needs a value"))
        };
        match a.as_str() {
            "--state" => out.state = PathBuf::from(value("--state")?),
            "--canon" => out.canon = Some(PathBuf::from(value("--canon")?)),
            "--bundle" => out.bundle = Some(PathBuf::from(value("--bundle")?)),
            "--bucket" => out.bucket = Some(value("--bucket")?),
            "--prefix" => out.prefix = value("--prefix")?,
            "--listen" => out.listen = value("--listen")?,
            "--max-bytes" => {
                let raw = value("--max-bytes")?;
                out.max_bytes = raw
                    .parse::<u64>()
                    .map_err(|_| format!("invalid --max-bytes `{raw}`"))?;
            }
            "--toplevel" => out.toplevel = Some(value("--toplevel")?),
            "--profile" => out.profile = value("--profile")?,
            "--action" => {
                let raw = value("--action")?;
                out.action = match raw.as_str() {
                    "switch" => SwitchAction::Switch,
                    "boot" => SwitchAction::Boot,
                    "test" => SwitchAction::Test,
                    "dry-activate" => SwitchAction::DryActivate,
                    _ => return Err(format!("invalid --action `{raw}`")),
                };
            }
            "--confirm-secs" => {
                let raw = value("--confirm-secs")?;
                out.confirm_secs = raw
                    .parse::<u64>()
                    .map_err(|_| format!("invalid --confirm-secs `{raw}`"))?;
            }
            "-h" | "--help" => return Err(String::new()),
            other if other.starts_with('-') => return Err(format!("unknown option {other}")),
            other if out.command.is_empty() => out.command = other.to_string(),
            other => return Err(format!("unexpected argument {other}")),
        }
    }
    let needs = |flag: &Option<PathBuf>, name: &str| {
        if flag.is_none() {
            Err(format!("{} needs {name}", out.command))
        } else {
            Ok(())
        }
    };
    match out.command.as_str() {
        "traits" | "events" => {}
        "trace" | "enforce" => needs(&out.canon, "--canon")?,
        "import" => needs(&out.bundle, "--bundle")?,
        "cache-proxy" => {
            if out.bucket.is_none() {
                return Err("cache-proxy needs --bucket".to_owned());
            }
        }
        "nix-switch" => {
            if out.toplevel.is_none() {
                return Err("nix-switch needs --toplevel".to_owned());
            }
        }
        "" => return Err(String::new()),
        other => return Err(format!("unknown command {other}")),
    }
    Ok(out)
}

/// Runs the command line and returns the exit status.
pub fn run(args: &[String], out: &mut impl Write, err: &mut impl Write) -> i32 {
    let args = match parse(args) {
        Ok(a) => a,
        Err(e) => {
            if !e.is_empty() {
                let _ = writeln!(err, "nomos-cell: {e}");
            }
            let _ = write!(err, "{USAGE}");
            return ERROR;
        }
    };
    let result = match args.command.as_str() {
        "traits" => traits(out, err),
        "trace" => trace(&args, out, err),
        "enforce" => enforce(&args, out, err),
        "import" => import(&args, out),
        "events" => events(&args, out, err),
        "cache-proxy" => run_cache_proxy(&args, out),
        "nix-switch" => nix_switch(&args, out),
        _ => Err("unreachable".into()),
    };
    match result {
        Ok(status) => status,
        Err(e) => {
            let _ = writeln!(err, "nomos-cell: {e}");
            ERROR
        }
    }
}

/// The artifact at `path`, decoded with the host reader.
pub fn load(path: &Path) -> Result<Canon, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let decoded = decode(&bytes, Profile::Cbor, &Reader::host())
        .map_err(|e| format!("{}: {e}", path.display()))?;
    Canon::try_from(&decoded.canon).map_err(|_| format!("{}: an empty label", path.display()))
}

/// The host, with systemd when a bus answers.
fn host(store: Option<FsContentStore>) -> Result<LinuxHost, String> {
    let mut host = LinuxHost::open(Path::new("/")).map_err(|e| format!("/: {}", e.0))?;
    if let Some(store) = store {
        host = host.with_source(Box::new(StoreSource(store)));
    }
    Ok(match Systemd::system() {
        Ok(systemd) => host.with_systemd(systemd),
        Err(_) => host,
    })
}

fn content(state: &Path) -> Result<FsContentStore, String> {
    let dir = state.join("content");
    FsContentStore::open(&dir).map_err(|e| format!("{}: {e}", dir.display()))
}

/// Mutation authority over the state directory, taken before anything else
/// is read or written there (cell-commands.md, Ownership). It is released
/// when the value is dropped, or when the process ends.
fn own(state: &Path) -> Result<StateLease, String> {
    StateLease::acquire(state).map_err(|e| e.to_string())
}

/// The journal of a state directory this process owns, replayed, with a torn
/// tail truncated. The directory exists and is safe: [`own`] saw to both.
fn journal(state: &Path) -> Result<(FileLog<Input>, u64), String> {
    let path = state.join("journal");
    let (log, recovery) = FileLog::open(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok((log, recovery.truncated))
}

/// The journal, read and never written (cell-commands.md, Read-Only
/// Commands): `None` when there is none. A final record cut short is
/// reported and left in place, since its batch was never acknowledged.
fn replay(state: &Path, err: &mut impl Write) -> Result<Option<Replayed<Input>>, String> {
    if !inspect_state(state).map_err(|e| e.to_string())? {
        return Ok(None);
    }
    let path = state.join("journal");
    let Some(seen) =
        FileLog::<Input>::inspect(&path).map_err(|e| format!("{}: {e}", path.display()))?
    else {
        return Ok(None);
    };
    if seen.torn > 0 {
        let _ = writeln!(
            err,
            "nomos-cell: the journal's last record is cut short ({} bytes); it is left in place, and `enforce` will truncate it",
            seen.torn
        );
    }
    Ok(Some(Replayed::new(seen.values)))
}

/// The Plan the Cell enforces after `snapshot` (cell-commands.md, Enforce).
pub fn plan(snapshot: &KernelSnapshot, canon: Canon) -> Result<Plan, String> {
    let generation = snapshot.fence().accepted().map_or(1, |(g, _)| g.0 + 1);
    Ok(Plan {
        id: PlanId::new("cell").ok_or("the plan id")?,
        generation: Generation(generation),
        canon,
        bound: BOUND,
        policy: Policy::new(CAPACITY, TIMEOUT, TIMEOUT, TIMEOUT),
        expires: None,
    })
}

fn traits(out: &mut impl Write, err: &mut impl Write) -> Result<i32, String> {
    let (found, missing) = host(None)?.traits();
    let _ = write!(out, "{}", render::traits(&found));
    for key in missing {
        let _ = writeln!(err, "nomos-cell: {key}: its source could not be read");
    }
    Ok(0)
}

/// Trace: enforce's pipeline, stopped before execution and never
/// journaled (cell-commands.md, Trace). `observe` is the only capability
/// it is handed.
pub fn trace_with(
    observe: &mut impl Observe,
    start: KernelSnapshot,
    recovered: bool,
    canon: Canon,
    now: nomos_core::observation::Instant,
) -> Result<(Report, BTreeMap<ResourceKey, ActionRecord>), String> {
    let conditions = canon.conditions();
    let mut snapshot = start;
    let mut queue = VecDeque::new();
    if recovered {
        queue.push_back(Input::Recovered);
    }
    queue.push_back(Input::Tick(now));
    queue.push_back(Input::Enforce(plan(&snapshot, canon)?));
    let mut last = Vec::new();
    // A Decision asks for Observations, then plans; a kernel that kept
    // asking would be a bug, and trace stops rather than loop.
    let mut steps = 0;
    while let Some(input) = queue.pop_front() {
        steps += 1;
        if steps > 16 {
            return Err("the kernel asked for Observations without planning".into());
        }
        let decision = step(&snapshot, input);
        snapshot = decision.snapshot;
        let mut applies = false;
        for effect in decision.effects {
            match effect {
                EffectRequest::Observe(keys) => {
                    let observed = observe.observe(&keys);
                    last = observed.clone();
                    queue.push_back(Input::Observed(observed));
                }
                EffectRequest::Apply(_) => applies = true,
            }
        }
        if applies {
            break;
        }
    }
    let actions = snapshot
        .round()
        .map(|r| r.actions.clone())
        .unwrap_or_default();
    Ok((Report::assess(&conditions, &last), actions))
}

fn trace(args: &Args, out: &mut impl Write, err: &mut impl Write) -> Result<i32, String> {
    let canon = load(args.canon.as_deref().ok_or("--canon")?)?;
    // The journal is read, never opened for writing: a trace records
    // nothing, and repairs nothing.
    let (start, recovered) = match replay(&args.state, err)? {
        Some(log) => {
            let recovered = !log.events_slice().is_empty();
            (JournaledCell::open(log).snapshot().clone(), recovered)
        }
        None => (KernelSnapshot::new(), false),
    };
    let offset_ns =
        nomos_substrate_linux::boot_clock::read_boot_clock_offset(&args.state, start.now().0);
    let mut host = host(None)?.with_clock_offset_ns(offset_ns);
    let (report, actions) = trace_with(
        &mut host,
        start,
        recovered,
        canon,
        nomos_substrate_linux::boot_clock::instant_with_offset(offset_ns),
    )?;
    let (text, status) = render::trace(&report, &actions);
    let _ = write!(out, "{text}");
    Ok(status)
}

fn import(args: &Args, out: &mut impl Write) -> Result<i32, String> {
    let _lease = own(&args.state)?;
    import_bundle(args, out)?;
    Ok(0)
}

/// Imports the bundle into the content store of a state directory this
/// process owns.
fn import_bundle(args: &Args, out: &mut impl Write) -> Result<(), String> {
    let dir = args.bundle.as_deref().ok_or("--bundle")?;
    let mut store = content(&args.state)?;
    let n = store
        .import(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?;
    let _ = writeln!(out, "imported {n} blobs from {}", dir.display());
    Ok(())
}

fn enforce(args: &Args, out: &mut impl Write, err: &mut impl Write) -> Result<i32, String> {
    // Held to the end of the run: a Cell that cannot own its state does
    // nothing, not even read the Canon.
    let _lease = own(&args.state)?;
    let canon = load(args.canon.as_deref().ok_or("--canon")?)?;
    if args.bundle.is_some() {
        import_bundle(args, out)?;
    }
    let store = content(&args.state)?;
    let (log, truncated) = journal(&args.state)?;
    if truncated > 0 {
        let _ = writeln!(
            err,
            "nomos-cell: the journal's last record was cut short; {truncated} bytes truncated"
        );
    }
    let recovered = !log.events_slice().is_empty();
    let max_persisted_ns = max_journal_instant(log.events_slice());
    let offset_ns =
        nomos_substrate_linux::boot_clock::reconcile_boot_clock(&args.state, max_persisted_ns)?;
    let mut host = host(Some(store))?
        .with_clock_offset_ns(offset_ns)
        .with_strict_deadline(true);
    let mut cell = JournaledCell::open(log);
    let full = |_| "the journal refused an append".to_string();
    if offset_ns > 0 {
        if recovered {
            cell.settle(Input::Recovered, &mut host).map_err(full)?;
        }
        cell.settle(Input::Tick(host.host_now()), &mut host)
            .map_err(full)?;
    }
    let recovered = recovered && offset_ns == 0;
    if recovered {
        cell.settle(Input::Recovered, &mut host).map_err(full)?;
    }
    cell.settle(Input::Tick(nomos_substrate_linux::now()), &mut host)
        .map_err(full)?;
    let plan = plan(cell.snapshot(), canon)?;
    let generation = plan.generation;
    cell.settle(Input::Enforce(plan), &mut host).map_err(full)?;
    let limit = std::time::Instant::now() + Duration::from_nanos(3 * TIMEOUT);
    let outcome: RunOutcome = loop {
        let current = cell
            .snapshot()
            .run()
            .filter(|r| r.plan.generation == generation)
            .and_then(|_| cell.snapshot().outcome().cloned());
        if let Some(o) = current {
            break o;
        }
        if cell
            .snapshot()
            .fence()
            .accepted()
            .is_none_or(|(g, _)| g != generation)
        {
            return Err("the kernel did not accept the Plan".into());
        }
        if std::time::Instant::now() >= limit {
            return Err("the run did not end before the Plan's timeouts".into());
        }
        std::thread::sleep(Duration::from_secs(1));
        cell.settle(Input::Tick(host.host_now()), &mut host)
            .map_err(full)?;
    };
    let (text, status) = render::outcome(&outcome);
    let _ = write!(out, "{text}");
    let _ = writeln!(out, "executions: {}", host.executions());
    Ok(status)
}

fn max_journal_instant(events: &[Input]) -> u64 {
    let mut max_ns = 0u64;
    for input in events {
        match input {
            Input::Tick(t) => max_ns = max_ns.max(t.0),
            Input::Enforce(p) => {
                if let Some(exp) = p.expires {
                    max_ns = max_ns.max(exp.0);
                }
            }
            Input::Observed(obs) => {
                for o in obs {
                    max_ns = max_ns.max(o.provenance().window().end().0);
                }
            }
            _ => {}
        }
    }
    max_ns
}

fn events(args: &Args, out: &mut impl Write, err: &mut impl Write) -> Result<i32, String> {
    let Some(log) = replay(&args.state, err)? else {
        return Ok(0);
    };
    for (i, e) in JournaledCell::open(log).events().iter().enumerate() {
        let _ = writeln!(out, "{} {}", i + 1, render::event(e));
    }
    Ok(0)
}

fn run_cache_proxy(args: &Args, out: &mut impl Write) -> Result<i32, String> {
    let bucket = args
        .bucket
        .as_deref()
        .ok_or_else(|| "cache-proxy needs --bucket".to_owned())?;
    let addr = crate::cache_proxy::parse_listen_addr(&args.listen)?;
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("tokio runtime init failed: {e}"))?;
    rt.block_on(async move {
        let auth = GcpTokenProvider::from_config(CloudAuthConfig::default());
        let gcs = GcsObjectStore::new(auth).map_err(|e| e.to_string())?;
        let service = Arc::new(
            CacheProxyService::with_max_bytes(gcs, bucket, &args.prefix, args.max_bytes)
                .map_err(|e| e.to_string())?,
        );
        let listener = tokio::net::TcpListener::bind(addr)
            .await
            .map_err(|e| format!("bind `{addr}` failed: {e}"))?;
        let _ = writeln!(
            out,
            "nomos-cell cache-proxy listening on http://{addr} bucket={bucket} prefix={}",
            args.prefix
        );
        crate::cache_proxy::serve_cache_proxy(listener, service)
            .await
            .map_err(|e| format!("cache-proxy serve error: {e}"))?;
        Ok(0)
    })
}

fn nix_switch(args: &Args, out: &mut impl Write) -> Result<i32, String> {
    let raw = args.toplevel.as_deref().ok_or("--toplevel")?;
    let toplevel = parse_store_path(raw).map_err(|e| format!("invalid --toplevel `{raw}`: {e}"))?;
    let mut ctrl = LinuxGenerationControl::new();
    let observed = ctrl
        .observe_generation(&args.profile)
        .map_err(|e| format!("observe generation failed: {e}"))?;
    let next_gen = observed.active_generation.unwrap_or(0).saturating_add(1);
    let initial = GenerationState::Idle {
        active: observed.current_system,
        active_generation: observed.active_generation,
    };
    let spec = GenerationSpec {
        generation: next_gen,
        toplevel,
        profile_name: args.profile.clone(),
        specialisation: None,
        action: args.action,
        confirm_window_ns: args.confirm_secs.saturating_mul(1_000_000_000),
    };
    let result = converge_generation(&mut ctrl, &initial, spec)
        .map_err(|e| format!("nix-switch failed: {e}"))?;
    match result {
        GenerationState::Confirmed {
            active,
            active_generation,
        } => {
            let _ = writeln!(
                out,
                "confirmed generation {active_generation}: {}",
                active.canonical_path()
            );
            Ok(0)
        }
        GenerationState::AwaitingConfirmation {
            target,
            target_generation,
            ..
        } => {
            let _ = writeln!(
                out,
                "awaiting-confirmation generation {target_generation}: {}",
                target.canonical_path()
            );
            Ok(0)
        }
        GenerationState::RolledBack {
            active,
            failed_target,
            reason,
            ..
        } => {
            let _ = writeln!(
                out,
                "rolled-back from {} to {} ({reason:?})",
                failed_target.canonical_path(),
                active.canonical_path()
            );
            Ok(4)
        }
        GenerationState::Idle { .. } => Ok(0),
        GenerationState::Failed { reason } => Err(format!("nix-switch failed: {reason:?}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Result<Args, String> {
        parse(&list.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn the_command_line_reads_as_the_usage_says() {
        let a = args(&[
            "--state", "/tmp/s", "enforce", "--canon", "c.cbor", "--bundle", "b",
        ])
        .unwrap();
        assert_eq!(a.command, "enforce");
        assert_eq!(a.state, PathBuf::from("/tmp/s"));
        assert_eq!(a.canon, Some(PathBuf::from("c.cbor")));
        assert_eq!(a.bundle, Some(PathBuf::from("b")));
        assert_eq!(args(&["traits"]).unwrap().state, PathBuf::from(STATE));
        assert!(args(&["trace"]).is_err(), "trace needs --canon");
        assert!(args(&["import"]).is_err(), "import needs --bundle");
        assert!(args(&["enforce", "--canon"]).is_err());
        assert!(args(&["frobnicate"]).is_err());
        assert!(args(&["events", "extra"]).is_err());
        assert!(args(&[]).is_err());
        assert!(
            args(&["nix-switch"]).is_err(),
            "nix-switch needs --toplevel"
        );
        let ns = args(&[
            "nix-switch",
            "--toplevel",
            "/nix/store/0123456789abcdfghijklmnpqrsvwxyz-nixos-system-test",
            "--action",
            "boot",
            "--confirm-secs",
            "90",
        ])
        .unwrap();
        assert_eq!(ns.command, "nix-switch");
        assert_eq!(ns.profile, "system");
        assert_eq!(ns.action, SwitchAction::Boot);
        assert_eq!(ns.confirm_secs, 90);
        assert!(args(&["nix-switch", "--toplevel", "x", "--action", "invalid"]).is_err());
    }
}
