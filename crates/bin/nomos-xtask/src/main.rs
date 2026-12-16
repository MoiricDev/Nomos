//! # nomos-xtask
//!
//! **Development tooling.** Invoked as `cargo xtask <command>` through the
//! alias in `.cargo/config.toml`. It lives in `crates/bin/` because that layer
//! may depend on anything, and nothing depends on it (ADR 0003).
//!
//! Commands:
//!
//! - `research verify <snapshot-dir>`: verify a research snapshot as a whole
//!   through `snapshot::verify_snapshot`, the same function the tests call.
//!   Manifest, coverage, strict NDJSON, JSON Schema, references, structural
//!   invariants, and negative controls all run; there is no weaker mode.
//!   Prints a report with one block per stage, or the failure's stable code.
//! - `research list <snapshot-dir>`: print the recommendations in review order.
//! - `research verify-all <research-dir>`: verify every `*/snapshot` under it.
//! - `research reproduce`: run the seven counterexample models of the draft
//!   formal documents and print their report as JSON.
//! - `research frozen --base <ref>`: fail if an accepted snapshot changed
//!   relative to the merge base with `<ref>`. Each change prints one `FROZEN`
//!   line with its stable code; an unavailable base fails closed.
//! - `check-layers [--manifest-path <Cargo.toml>]`: the dependency-policy
//!   check of ADR 0000 over the declared and resolved graphs. Prints the
//!   report as JSON and one `FORBIDDEN` line per violation, with its stable
//!   rule code, both packages, both layers, and the dependency kind.
//! - `check-core-purity [--manifest-path <Cargo.toml>]`: the core purity
//!   policy of `crates/core/PURITY.toml` (ADR 0016) over the declared and
//!   resolved graphs and the crate roots. Prints the report as JSON and one
//!   `IMPURE` line per violation, with its stable code.
//! - `check-canon-build [--manifest-path <Cargo.toml>]`: a Canon crate's
//!   build runs no procedural macro and no build script (canon-ir.md,
//!   Provenance), over its resolved graph; the authoring kit unless a
//!   manifest is named. Prints one `REFUSED` line per package, with its
//!   stable code.
//! - `check-trust-boundary --base <ref> [--release]`: every non-merge commit
//!   since the merge base with `<ref>` declares the oracle it changes (ADR
//!   0015), in a `Trust-Boundary:` line, and adds no undeclared escape hatch.
//!   Prints one `UNDECLARED` line per violation, with its stable code. With
//!   `--release`, whose base must be a `v*` tag, a pattern the policy dates
//!   with `since` is applied only to commits that descend from that commit.
//! - `receipts validate [--dir <dir>]`: every receipt under
//!   `verification/receipts/` is one strict JSON object per line, satisfies
//!   `verification/receipt.schema.json`, names a check registered in
//!   `verification/checks.toml`, and claims `passed` only with evidence of a
//!   zero exit status. Prints one `REJECTED` line per violation.
//! - `receipts record <check-id> --out <file> -- <command...>`: runs the
//!   command, never through a shell, and appends a receipt written from what
//!   happened. Exits non-zero when the command did.
//! - `hermeticity [--scratch <dir>] [--out <file>]`: experiment
//!   `build-hermeticity`. Builds the Canon authoring crate twice in
//!   isolation, runs its generators, compares the IR, and records every
//!   undeclared input the jobs touched. Prints the record as JSON and one
//!   `LEAK` line per failed check; needs `strace`, `unshare`, and `valgrind`,
//!   and fails when one is missing. With `--control build-script` it builds
//!   the negative control `tests/fixtures/canon/authoring-build-script`
//!   instead, runs only the build checks, and names in the record the checks
//!   that ran, those that did not apply, and the one it must fail,
//!   `build-executes-only-the-toolchain`. A control run exits non-zero when
//!   any check fails, the expected one included, and says on its last line
//!   whether the control fired exactly as expected.
//! - `mutants semantic [--corpus <corpus.toml>]`: applies every active
//!   semantic mutant of `tests/semantic-mutants/corpus.toml` to a scratch
//!   copy of the workspace and runs its named test, which must fail. Prints
//!   one line per mutant with its outcome.
//! - `generator-variance [--candidates <dir>] [--out <file>]`: experiment
//!   `generator-variance`. Splices each candidate implementation of the
//!   assessment functions into a scratch copy of the workspace, runs its own
//!   tests, the fixed oracle, and the semantic mutants of the reference
//!   against its tests, and compares every candidate that compiles on
//!   exhaustive bounded and generated inputs. Prints the record as JSON; fails
//!   only when the negative control is not reported as own-tests-accepted and
//!   oracle-rejected, or a step cannot run. A candidate's outcome never fails it.
//! - `debian --release <12|13> [--test <package>/<test>] [--out <file>]`:
//!   the Linux suites on a disposable Debian container with systemd as PID 1
//!   (Phase 1 plan, decision 4). Builds the tests as static binaries, runs
//!   each in the container as root, and prints the record as JSON; fails
//!   when the harness cannot run or any test fails. Needs Docker and the
//!   `x86_64-unknown-linux-musl` target.
//! - `check-release-base --base <tag> [--main <ref>]`: the trusted base of a
//!   release is the previous release tag (`docs/formal/verification-strategy.md`,
//!   Release Admission). Refuses, with a stable code, a base that cannot be
//!   resolved, is not a release tag, is the tagged commit, or is not its
//!   ancestor, and a tagged commit `main` does not contain.
//! - `check-release-chain --package <deb> --record <file>... --tag <tag>
//!   --commit <sha> [--out <file>]`: every Debian suite ran the exact package
//!   the release publishes, and passed. Writes the release's evidence file.
//! - `check-evidence-tests`: the evidence-bearing tests the semantic-mutant
//!   corpus names are protected by their path or by their pin in
//!   `verification/evidence-oracles.toml`, and `docs/formal/oracle-map.md`
//!   is the map they generate. `evidence-tests write` regenerates both.
//! - `check-workflow-pins [--dir <dir>]`: every action a workflow uses is
//!   pinned to a full commit SHA.
//! - `debian-minimal --release <12|13> --package <dir> [--control omit-systemd]`:
//!   the Cell's package on a minimal Debian host, the base image and the
//!   package and nothing else (alpha.2 issue #35). Every other package on it
//!   is one the package's `Depends:` pulled in. With `--control omit-systemd`
//!   it builds the package without that dependency and passes only when the
//!   host then cannot boot systemd.
//! - `package [--version <v>] [--out <dir>] [--upgrade-fixture <dir>]`: the Cell as a Debian package
//!   (`16-alpha-release`). Builds `nomos-cell` as a static release binary
//!   and assembles `nomos-cell_<version>_amd64.deb` with its service, timer,
//!   and maintainer scripts, at the workspace's version in Debian form
//!   unless one is named. Prints the package's path and SHA-256. Needs the
//!   `x86_64-unknown-linux-musl` target and `dpkg-deb`.
//!
//! The tool checks artifact integrity and workspace policy. It establishes
//! nothing about Nomos semantics.

mod canon_build;
mod counterexamples;
mod debian;
mod error;
mod evidence;
mod freeze;
mod generator_variance;
mod graph;
mod hermeticity;
mod layers;
mod manifest;
mod package;
mod package_loom;
mod pins;
mod purity;
mod receipt;
mod release;
#[cfg(test)]
mod scratch;
mod semantic;
mod snapshot;
mod strict_json;
use nomos_xtask::{
    capabilities, change_template, fuzz, hygiene, jj_setup, mutants_diff, schema, tooling_mcp,
    trust, verify_slice,
};
use stats_alloc::StatsAlloc;

#[global_allocator]
static GLOBAL_ALLOC: StatsAlloc<std::alloc::System> = StatsAlloc::system();

use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "usage:
  cargo xtask research verify     <snapshot-dir> [--report <file>]
  cargo xtask research verify-all <research-dir>
  cargo xtask research list       <snapshot-dir>
  cargo xtask research reproduce  [--out <file>]
  cargo xtask research frozen     --base <ref>
  cargo xtask check-layers        [--manifest-path <Cargo.toml>]
  cargo xtask check-core-purity   [--manifest-path <Cargo.toml>]
  cargo xtask check-canon-build   [--manifest-path <Cargo.toml>]
  cargo xtask check-trust-boundary --base <ref> [--release]
  cargo xtask check-release-base  --base <tag> [--main <ref>]
  cargo xtask check-release-chain --package <deb> --record <debian-record.json>... --tag <tag> --commit <sha> [--out <evidence.json>]
  cargo xtask check-evidence-tests
  cargo xtask evidence-tests      write
  cargo xtask check-workflow-pins [--dir <workflows-dir>]
  cargo xtask capabilities check
  cargo xtask check-test-hygiene
  cargo xtask check-change-template --file <path>
  cargo xtask fuzz                [--target <name>] [--iterations <k>] [--replay-only]
  cargo xtask mutants semantic    [--corpus <corpus.toml>]
  cargo xtask mutants diff        --base <ref> [--limit <k>]
  cargo xtask verify-slice        --base <ref> [--iterations <k>] [--diff-limit <k>]
  cargo xtask lookup crate        <crate-name> [--filter <symbol>]
  cargo xtask lookup symbol       <query>
  cargo xtask lookup diagnostics  [-p <package>]
  cargo xtask lookup nixos-option <option-path>
  cargo xtask lookup nixpkgs      <attr-path>
  cargo xtask mcp                 [--root <workspace-dir>]
  cargo xtask jj-setup
  cargo xtask stack check         --base <ref>
  cargo xtask receipts validate   [--dir <receipts-dir>]
  cargo xtask receipts record     <check-id> --out <file.ndjson> [--unchecked <text>] [--properties a,b] -- <command...>
  cargo xtask hermeticity         [--scratch <dir>] [--out <file.json>] [--control build-script]
  cargo xtask generator-variance  [--candidates <dir>] [--out <file.json>]
  cargo xtask debian              --release <12|13> [--test <package>/<test>] [--package <dir> [--expect-sha256 <hex>]] [--out <file.json>]
  cargo xtask debian-minimal      --release <12|13> --package <dir> [--expect-sha256 <hex>] [--control omit-systemd] [--out <file.json>]
  cargo xtask package             [--version <debian-version>] [--out <dir>] [--upgrade-fixture <dir>]";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let outcome = match words.as_slice() {
        ["research", "verify", dir, rest @ ..] => verify(Path::new(dir), rest),
        ["research", "verify-all", dir] => verify_all(Path::new(dir)),
        ["research", "frozen", rest @ ..] => frozen(rest),
        ["check-layers", rest @ ..] => check_layers(rest),
        ["check-core-purity", rest @ ..] => check_core_purity(rest),
        ["check-canon-build", rest @ ..] => check_canon_build(rest),
        ["check-trust-boundary", rest @ ..] => check_trust_boundary(rest),
        ["check-release-base", rest @ ..] => check_release_base(rest),
        ["check-release-chain", rest @ ..] => check_release_chain(rest),
        ["check-evidence-tests"] => check_evidence_tests(),
        ["evidence-tests", "write"] => evidence_tests_write(),
        ["check-workflow-pins", rest @ ..] => check_workflow_pins(rest),
        ["capabilities", "check"] => capabilities_check(),
        ["check-test-hygiene"] => check_test_hygiene(),
        ["check-change-template", rest @ ..] => check_change_template(rest),
        ["fuzz", rest @ ..] => fuzz_cmd(rest),
        ["jj-setup"] => jj_setup_cmd(),
        ["stack", "check", rest @ ..] => stack_check(rest),
        ["receipts", "validate", rest @ ..] => receipts_validate(rest),
        ["receipts", "record", check_id, rest @ ..] => receipts_record(check_id, rest),
        ["mutants", "semantic", rest @ ..] => mutants_semantic(rest),
        ["mutants", "diff", rest @ ..] => mutants_diff_cmd(rest),
        ["verify-slice", rest @ ..] => verify_slice_cmd(rest),
        ["lookup", rest @ ..] => lookup_cmd(rest),
        ["mcp", rest @ ..] => mcp_cmd(rest),
        ["hermeticity", rest @ ..] => hermeticity(rest),
        ["generator-variance", rest @ ..] => generator_variance(rest),
        ["debian", rest @ ..] => debian(rest),
        ["debian-minimal", rest @ ..] => debian_minimal(rest),
        ["package", rest @ ..] => package(rest),
        ["research", "list", dir] => list(Path::new(dir)),
        ["research", "reproduce", rest @ ..] => reproduce(rest),
        _ => Err(USAGE.to_string()),
    };
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

/// Reads `--flag <value>` pairs and bare `--flag` switches from the tail of a command line.
fn option<'a>(rest: &'a [&'a str], flag: &str) -> Result<Option<&'a str>, String> {
    match rest.iter().position(|w| *w == flag) {
        None => Ok(None),
        Some(i) => rest
            .get(i + 1)
            .copied()
            .map(Some)
            .ok_or_else(|| format!("{flag} needs a value\n{USAGE}")),
    }
}

fn verify(dir: &Path, rest: &[&str]) -> Result<(), String> {
    let report_path = option(rest, "--report")?.map(PathBuf::from);
    let report = snapshot::verify_snapshot(dir)?;
    for name in report.files() {
        eprintln!("{name}: OK");
    }
    let rendered = serde_json::to_string_pretty(&report).map_err(|e| e.to_string())? + "\n";
    if let Some(path) = report_path {
        std::fs::write(&path, &rendered).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    print!("{rendered}");
    Ok(())
}

fn verify_all(research: &Path) -> Result<(), String> {
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(research)
        .map_err(|e| format!("{}: {e}", research.display()))?
        .filter_map(Result::ok)
        .map(|entry| entry.path().join("snapshot"))
        .filter(|snapshot| snapshot.is_dir())
        .collect();
    dirs.sort();
    if dirs.is_empty() {
        return Err(format!("{}: no */snapshot directories", research.display()));
    }
    for dir in dirs {
        let report = snapshot::verify_snapshot(&dir)?;
        println!(
            "{}: verified ({} files)",
            dir.display(),
            report.files().len()
        );
    }
    Ok(())
}

fn frozen(rest: &[&str]) -> Result<(), String> {
    let base =
        option(rest, "--base")?.ok_or_else(|| format!("--base <ref> is required\n{USAGE}"))?;
    let root = std::env::current_dir().map_err(|e| e.to_string())?;
    let violations = freeze::frozen(&root, base)?;
    if violations.is_empty() {
        println!("research snapshots unchanged since the merge base with {base}");
        return Ok(());
    }
    for violation in &violations {
        eprintln!("FROZEN {violation}");
    }
    Err(format!(
        "{} change(s) to accepted research snapshots; a revision is a new dated snapshot",
        violations.len()
    ))
}

fn debian(rest: &[&str]) -> Result<(), String> {
    let root = std::env::current_dir().map_err(|e| e.to_string())?;
    let release =
        option(rest, "--release")?.ok_or_else(|| format!("--release is required\n{USAGE}"))?;
    let tests: Vec<(String, String)> = match option(rest, "--test")? {
        Some(t) => {
            let (package, test) = t
                .split_once('/')
                .ok_or_else(|| format!("--test {t}: expected <package>/<test>"))?;
            vec![(package.to_string(), test.to_string())]
        }
        None => debian::DEFAULT_TESTS
            .iter()
            .map(|(p, t)| (p.to_string(), t.to_string()))
            .collect(),
    };
    let package = option(rest, "--package")?.map(PathBuf::from);
    let selection = debian::Selection {
        package: package.as_deref(),
        expect_sha256: option(rest, "--expect-sha256")?,
        ..debian::Selection::default()
    };
    let record = debian::run_suites(&root, release, &tests, selection)?;
    let rendered = serde_json::to_string_pretty(&record).map_err(|e| e.to_string())? + "\n";
    if let Some(out) = option(rest, "--out")? {
        std::fs::write(out, &rendered).map_err(|e| format!("{out}: {e}"))?;
    }
    print!("{rendered}");
    if record.passed() {
        Ok(())
    } else {
        Err(format!("the suites failed on {}", record.os_release))
    }
}

/// The Cell's package on a minimal Debian host (alpha.2 issue #35): the base
/// image and the package, nothing else, so a runtime dependency the package
/// does not declare is missing. With `--control omit-systemd` it builds the
/// package without that dependency and passes only if the host then fails
/// to boot systemd, the negative control of the check.
fn debian_minimal(rest: &[&str]) -> Result<(), String> {
    let root = std::env::current_dir().map_err(|e| e.to_string())?;
    let release =
        option(rest, "--release")?.ok_or_else(|| format!("--release is required\n{USAGE}"))?;
    let dir = PathBuf::from(
        option(rest, "--package")?.ok_or_else(|| format!("--package is required\n{USAGE}"))?,
    );
    let (deb, _) = package::prebuilt(&dir, option(rest, "--expect-sha256")?)?;
    let tests = vec![("nomos-cell".to_string(), debian::MINIMAL_TEST.to_string())];
    let control = option(rest, "--control")?;
    let deb = match control {
        None => deb,
        Some("omit-systemd") => {
            // The same binary, with the dependency the host needs left out.
            let out = root.join("target/debian-minimal-control");
            let binary = package::binary(&root)?;
            let depends: Vec<&str> = package::DEPENDS
                .iter()
                .copied()
                .filter(|d| *d != "systemd")
                .collect();
            package::assemble_with(&root, &binary, &out, "0.0.0~control", &depends)?
        }
        Some(other) => return Err(format!("--control {other}: expected omit-systemd")),
    };
    let selection = debian::Selection {
        minimal: Some(&deb),
        ..debian::Selection::default()
    };
    let outcome = debian::run_suites(&root, release, &tests, selection);
    if control.is_some() {
        return match outcome {
            // Without systemd the image has no init to start: the container
            // cannot be created, or it never reaches a running systemd.
            Err(e)
                if e.contains("/lib/systemd/systemd") || e.contains("systemd in the container") =>
            {
                println!(
                    "control fired as expected: without its dependency on systemd the minimal host never boots systemd ({})",
                    e.lines().next().unwrap_or_default()
                );
                Ok(())
            }
            Err(e) => Err(format!("the control failed, but not as expected: {e}")),
            Ok(record) => Err(format!(
                "the control did not fire: the minimal host without the dependency ran its suites on {}",
                record.os_release
            )),
        };
    }
    let record = outcome?;
    let rendered = serde_json::to_string_pretty(&record).map_err(|e| e.to_string())? + "\n";
    if let Some(out) = option(rest, "--out")? {
        std::fs::write(out, &rendered).map_err(|e| format!("{out}: {e}"))?;
    }
    print!("{rendered}");
    if record.passed() {
        Ok(())
    } else {
        Err(format!("the suites failed on {}", record.os_release))
    }
}

fn package(rest: &[&str]) -> Result<(), String> {
    let root = std::env::current_dir().map_err(|e| e.to_string())?;
    let version = match option(rest, "--version")? {
        Some(v) => v.to_string(),
        None => package::debian_version(&package::workspace_version(&root)?),
    };
    let out = root.join(option(rest, "--out")?.unwrap_or("target/deb"));
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let binary = package::binary(&root)?;
    let cell_deb = package::assemble(&root, &binary, &out, &version)?;
    let mut debs = vec![cell_deb.clone()];
    if !rest.contains(&"--cell-only") {
        let loom_bin = package_loom::loom_binary(&root)?;
        let loom_deb = package_loom::assemble_loom(&root, &loom_bin, &out, &version)?;
        debs.push(loom_deb);
    }
    let refs: Vec<&Path> = debs.iter().map(PathBuf::as_path).collect();
    package_loom::write_checksums_multi(&refs)?;
    for deb in &debs {
        println!("{} {}", deb.display(), package::sha256(deb)?);
    }
    // The upgrade fixture is the same binary at a later version, for the
    // install test; it is validated, never published.
    if let Some(dir) = option(rest, "--upgrade-fixture")? {
        let dir = root.join(dir);
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let fixture = package::assemble(&root, &binary, &dir, &format!("{version}+upgrade1"))?;
        println!("{} {}", fixture.display(), package::sha256(&fixture)?);
    }
    Ok(())
}

fn hermeticity(rest: &[&str]) -> Result<(), String> {
    let root = std::env::current_dir().map_err(|e| e.to_string())?;
    let scratch = option(rest, "--scratch")?
        .map(|s| root.join(s))
        // Outside the workspace: Cargo reads `.cargo/config.toml` in every
        // ancestor of the build, and the workspace's own would be read.
        .unwrap_or_else(|| std::env::temp_dir().join("nomos-hermeticity"));
    let subject = hermeticity::Subject::from_control(option(rest, "--control")?)?;
    let record = hermeticity::run(&root, &scratch, subject)?;
    let rendered = serde_json::to_string_pretty(&record).map_err(|e| e.to_string())? + "\n";
    if let Some(out) = option(rest, "--out")? {
        std::fs::write(out, &rendered).map_err(|e| format!("{out}: {e}"))?;
    }
    print!("{rendered}");
    let failures = record.failures();
    for check in &failures {
        eprintln!("LEAK [{check}]");
    }
    match record.control_fired() {
        Some(true) => {
            eprintln!("control fired: it failed exactly the checks it exists to fail")
        }
        Some(false) => eprintln!(
            "CONTROL DID NOT FIRE AS EXPECTED: the failed checks are not exactly the expected ones"
        ),
        None => {}
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{} build-hermeticity check(s) failed",
            failures.len()
        ))
    }
}

fn generator_variance(rest: &[&str]) -> Result<(), String> {
    let root = std::env::current_dir().map_err(|e| e.to_string())?;
    let candidates = option(rest, "--candidates")?
        .map(|c| root.join(c))
        .unwrap_or_else(|| root.join("tests/fixtures/generator-variance"));
    let record = generator_variance::run(&generator_variance::Options {
        candidates,
        // Outside the workspace, for the reason `hermeticity` gives.
        scratch: std::env::temp_dir()
            .join(format!("nomos-generator-variance-{}", std::process::id())),
        // Shared with the semantic-mutant runner: both build scratch copies
        // of the same workspace, so the dependencies build once.
        target_dir: root.join("target/semantic-mutants"),
        root,
    })?;
    let rendered = serde_json::to_string_pretty(&record).map_err(|e| e.to_string())? + "\n";
    if let Some(out) = option(rest, "--out")? {
        std::fs::write(out, &rendered).map_err(|e| format!("{out}: {e}"))?;
    }
    print!("{rendered}");
    let failures = record.failures();
    for failure in &failures {
        eprintln!("NOT MEASURING [{failure}]");
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(format!("{} harness check(s) failed", failures.len()))
    }
}

fn check_layers(rest: &[&str]) -> Result<(), String> {
    let manifest_path = option(rest, "--manifest-path")?
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("Cargo.toml"));
    let report = layers::check(&layers::Options {
        manifest_path,
        locked: true,
        offline: false,
    })?;
    let rendered = serde_json::to_string_pretty(&report).map_err(|e| e.to_string())? + "\n";
    print!("{rendered}");
    for violation in report.violations() {
        eprintln!("FORBIDDEN {violation}");
    }
    if report.violations().is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{} forbidden workspace edge(s); see ADR 0000",
            report.violations().len()
        ))
    }
}

fn check_core_purity(rest: &[&str]) -> Result<(), String> {
    let manifest_path = option(rest, "--manifest-path")?
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("Cargo.toml"));
    let report = purity::check(&layers::Options {
        manifest_path,
        locked: true,
        offline: false,
    })?;
    let rendered = serde_json::to_string_pretty(&report).map_err(|e| e.to_string())? + "\n";
    print!("{rendered}");
    for violation in report.violations() {
        eprintln!("IMPURE {violation}");
    }
    if report.violations().is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{} core purity violation(s); see {}",
            report.violations().len(),
            purity::POLICY_PATH
        ))
    }
}

fn check_canon_build(rest: &[&str]) -> Result<(), String> {
    let manifest_path = option(rest, "--manifest-path")?
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("kit/canon/Cargo.toml"));
    let violations = canon_build::check(&manifest_path)?;
    for violation in &violations {
        eprintln!("REFUSED {violation}");
    }
    if violations.is_empty() {
        println!(
            "{}: the build runs no procedural macro and no build script",
            manifest_path.display()
        );
        Ok(())
    } else {
        Err(format!(
            "{} package(s) run code at build time; see docs/formal/canon-ir.md, Provenance",
            violations.len()
        ))
    }
}

/// Every value of a repeated `--flag <value>`.
fn options<'a>(rest: &'a [&'a str], flag: &str) -> Vec<&'a str> {
    rest.windows(2)
        .filter(|w| w[0] == flag)
        .map(|w| w[1])
        .collect()
}

fn check_release_base(rest: &[&str]) -> Result<(), String> {
    let base =
        option(rest, "--base")?.ok_or_else(|| format!("--base <tag> is required\n{USAGE}"))?;
    let main = option(rest, "--main")?.unwrap_or("origin/main");
    let root = std::env::current_dir().map_err(|e| e.to_string())?;
    let report = release::check_base(&root, base, main)?;
    println!(
        "{}",
        serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?
    );
    for refusal in &report.refusals {
        eprintln!("REFUSED {refusal}");
    }
    if report.refusals.is_empty() {
        println!(
            "release {} is checked against {base}, {} commit(s) before it, and is on {main}",
            report.head,
            report.commits_since_base.unwrap_or(0)
        );
        Ok(())
    } else {
        Err(format!(
            "{} refusal(s): the release has no trusted base",
            report.refusals.len()
        ))
    }
}

fn check_release_chain(rest: &[&str]) -> Result<(), String> {
    let need =
        |flag: &str| option(rest, flag)?.ok_or_else(|| format!("{flag} is required\n{USAGE}"));
    let package = PathBuf::from(need("--package")?);
    let records: Vec<PathBuf> = options(rest, "--record")
        .into_iter()
        .map(PathBuf::from)
        .collect();
    if records.is_empty() {
        return Err(format!("--record is required\n{USAGE}"));
    }
    let report = release::check_chain(
        &package,
        &records,
        need("--tag")?,
        need("--commit")?,
        &debian::RELEASES,
    )?;
    let rendered = serde_json::to_string_pretty(&report).map_err(|e| e.to_string())? + "\n";
    if let Some(out) = option(rest, "--out")? {
        std::fs::write(out, &rendered).map_err(|e| format!("{out}: {e}"))?;
    }
    print!("{rendered}");
    for refusal in &report.refusals {
        eprintln!("REFUSED {refusal}");
    }
    if report.refusals.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{} refusal(s): the release does not publish what was validated",
            report.refusals.len()
        ))
    }
}

fn check_evidence_tests() -> Result<(), String> {
    let root = std::env::current_dir().map_err(|e| e.to_string())?;
    let violations = evidence::check(&root)?;
    for v in &violations {
        eprintln!("ORACLE {v}");
    }
    if violations.is_empty() {
        println!("every evidence-bearing test is protected, and the oracle map is current");
        Ok(())
    } else {
        Err(format!(
            "{} evidence test violation(s); see {}",
            violations.len(),
            evidence::PINS_PATH
        ))
    }
}

fn evidence_tests_write() -> Result<(), String> {
    let root = std::env::current_dir().map_err(|e| e.to_string())?;
    evidence::write(&root)?;
    println!("wrote {} and {}", evidence::PINS_PATH, evidence::MAP_PATH);
    Ok(())
}

fn check_workflow_pins(rest: &[&str]) -> Result<(), String> {
    let dir = PathBuf::from(option(rest, "--dir")?.unwrap_or(".github/workflows"));
    let found = pins::check(&dir)?;
    for f in &found {
        eprintln!("UNPINNED {f}");
    }
    if found.is_empty() {
        println!(
            "every action in {} is pinned to a full commit SHA",
            dir.display()
        );
        Ok(())
    } else {
        Err(format!("{} unpinned action(s)", found.len()))
    }
}

fn capabilities_check() -> Result<(), String> {
    let root = std::env::current_dir().map_err(|e| e.to_string())?;
    let report = capabilities::check(&root)?;
    let rendered = serde_json::to_string_pretty(&report).map_err(|e| e.to_string())? + "\n";
    print!("{rendered}");
    for v in &report.violations {
        eprintln!("{v}");
    }
    if report.violations.is_empty() {
        println!("{} capability registration(s) verified", report.checked);
        Ok(())
    } else {
        Err(format!(
            "{} capability violation(s); see {}",
            report.violations.len(),
            capabilities::REGISTRY_PATH
        ))
    }
}

fn check_change_template(rest: &[&str]) -> Result<(), String> {
    let file =
        option(rest, "--file")?.ok_or_else(|| format!("--file <path> is required\n{USAGE}"))?;
    let violations = change_template::check_file(Path::new(file))?;
    for v in &violations {
        eprintln!("{v}");
    }
    if violations.is_empty() {
        println!("{file}: template valid");
        Ok(())
    } else {
        Err(format!(
            "{} template violation(s) in {file}",
            violations.len()
        ))
    }
}

fn jj_setup_cmd() -> Result<(), String> {
    let root = std::env::current_dir().map_err(|e| e.to_string())?;
    jj_setup::install_jj_config(&root)?;
    println!(
        "installed {} into .jj/repo/config.toml",
        jj_setup::NOMOS_JJ_CONFIG
    );
    Ok(())
}

fn stack_check(rest: &[&str]) -> Result<(), String> {
    let base =
        option(rest, "--base")?.ok_or_else(|| format!("--base <ref> is required\n{USAGE}"))?;
    let root = std::env::current_dir().map_err(|e| e.to_string())?;
    let report = jj_setup::stack_check(&root, base)?;
    let rendered = serde_json::to_string_pretty(&report).map_err(|e| e.to_string())? + "\n";
    print!("{rendered}");
    for violation in report.violations() {
        eprintln!("UNDECLARED {violation}");
    }
    if report.violations().is_empty() {
        println!(
            "{} commit(s) since the merge base with {base} declare their trust-boundary changes",
            report.commits_checked()
        );
        Ok(())
    } else {
        Err(format!(
            "{} trust-boundary violation(s); see {}",
            report.violations().len(),
            trust::POLICY_PATH
        ))
    }
}

fn check_trust_boundary(rest: &[&str]) -> Result<(), String> {
    let base =
        option(rest, "--base")?.ok_or_else(|| format!("--base <ref> is required\n{USAGE}"))?;
    let release = rest.contains(&"--release");
    let root = std::env::current_dir().map_err(|e| e.to_string())?;
    let report = trust::check(&root, base, release)?;
    let rendered = serde_json::to_string_pretty(&report).map_err(|e| e.to_string())? + "\n";
    print!("{rendered}");
    for violation in report.violations() {
        eprintln!("UNDECLARED {violation}");
    }
    if report.violations().is_empty() {
        println!(
            "{} commit(s) since the merge base with {base} declare their trust-boundary changes",
            report.commits_checked()
        );
        Ok(())
    } else {
        Err(format!(
            "{} trust-boundary violation(s); see {}",
            report.violations().len(),
            trust::POLICY_PATH
        ))
    }
}

fn receipts_validate(rest: &[&str]) -> Result<(), String> {
    let root = std::env::current_dir().map_err(|e| e.to_string())?;
    let mut paths = receipt::Paths::under(&root);
    if let Some(dir) = option(rest, "--dir")? {
        paths.receipts = PathBuf::from(dir);
    }
    let report = receipt::validate(&paths)?;
    let rendered = serde_json::to_string_pretty(&report).map_err(|e| e.to_string())? + "\n";
    print!("{rendered}");
    for violation in report.violations() {
        eprintln!("REJECTED {violation}");
    }
    if report.violations().is_empty() {
        println!("{} receipt(s) valid", report.receipts());
        Ok(())
    } else {
        Err(format!(
            "{} receipt violation(s); see {}",
            report.violations().len(),
            receipt::SCHEMA_PATH
        ))
    }
}

fn receipts_record(check_id: &str, rest: &[&str]) -> Result<(), String> {
    let (options, argv) = match rest.iter().position(|w| *w == "--") {
        Some(i) => (&rest[..i], &rest[i + 1..]),
        None => return Err(format!("the command follows --\n{USAGE}")),
    };
    let out = option(options, "--out")?
        .map(PathBuf::from)
        .ok_or_else(|| format!("--out <file.ndjson> is required\n{USAGE}"))?;
    let unchecked = option(options, "--unchecked")?
        .unwrap_or("not stated")
        .to_owned();
    let properties: Vec<String> = option(options, "--properties")?
        .map(|p| p.split(',').map(str::to_owned).collect())
        .unwrap_or_default();
    let root = std::env::current_dir().map_err(|e| e.to_string())?;
    let line = receipt::record(&receipt::Context {
        root,
        check_id: check_id.to_owned(),
        argv: argv.iter().map(|w| (*w).to_owned()).collect(),
        properties,
        unchecked,
        out: Some(out.clone()),
    })?;
    let rendered = serde_json::to_string(&line).map_err(|e| e.to_string())? + "\n";
    let mut existing = std::fs::read_to_string(&out).unwrap_or_default();
    if !existing.is_empty() && !existing.ends_with('\n') {
        existing.push('\n');
    }
    existing.push_str(&rendered);
    std::fs::write(&out, existing).map_err(|e| format!("{}: {e}", out.display()))?;
    print!("{rendered}");
    if line["result"] == "passed" {
        Ok(())
    } else {
        Err(format!("{check_id}: recorded as {}", line["result"]))
    }
}

fn mutants_semantic(rest: &[&str]) -> Result<(), String> {
    let root = std::env::current_dir().map_err(|e| e.to_string())?;
    let corpus = option(rest, "--corpus")?
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join(semantic::CORPUS_PATH));
    let report = semantic::run(&semantic::Options {
        target_dir: root.join("target/semantic-mutants"),
        root,
        corpus,
        offline: false,
    })?;
    let rendered = serde_json::to_string_pretty(&report).map_err(|e| e.to_string())? + "\n";
    print!("{rendered}");
    for row in report.rows() {
        eprintln!("{row}");
    }
    let failures = report.failures();
    if failures.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{} active semantic mutant(s) not caught by their named test",
            failures.len()
        ))
    }
}

fn list(dir: &Path) -> Result<(), String> {
    let graph_path = dir.join("nomos-research.ndjson");
    for line in graph::recommendation_index(&graph_path)? {
        println!("{line}");
    }
    Ok(())
}

fn reproduce(rest: &[&str]) -> Result<(), String> {
    let out = option(rest, "--out")?.map(PathBuf::from);
    let report = counterexamples::report();
    let rendered = serde_json::to_string_pretty(&report).map_err(|e| e.to_string())? + "\n";
    if let Some(path) = out {
        std::fs::write(&path, &rendered).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    print!("{rendered}");
    Ok(())
}

fn check_test_hygiene() -> Result<(), String> {
    let root = std::env::current_dir().map_err(|e| e.to_string())?;
    let report = hygiene::check(&root)?;
    let rendered = serde_json::to_string_pretty(&report).map_err(|e| e.to_string())? + "\n";
    print!("{rendered}");
    for v in &report.violations {
        eprintln!("{v}");
    }
    if report.violations.is_empty() {
        println!(
            "checked {} member path(s) and {} evidence test(s): 0 hygiene violations",
            report.members_checked, report.tests_checked
        );
        Ok(())
    } else {
        Err(format!(
            "{} test-hygiene violation(s) found",
            report.violations.len()
        ))
    }
}

fn fuzz_cmd(rest: &[&str]) -> Result<(), String> {
    let root = std::env::current_dir().map_err(|e| e.to_string())?;
    let target = option(rest, "--target")?;
    let replay_only = rest.contains(&"--replay-only");
    let iterations = match option(rest, "--iterations")? {
        Some(s) => s
            .parse::<usize>()
            .map_err(|e| format!("invalid --iterations `{s}`: {e}"))?,
        None => fuzz::DEFAULT_ITERATIONS,
    };
    let report = fuzz::run(&root, target, iterations, replay_only, Some(&GLOBAL_ALLOC))?;
    let rendered = serde_json::to_string_pretty(&report).map_err(|e| e.to_string())? + "\n";
    print!("{rendered}");
    for v in &report.violations {
        eprintln!("{v}");
    }
    if report.violations.is_empty() {
        println!(
            "fuzz passed across {} target(s) with all cover milestones reached and allocation ceilings respected",
            report.targets.len()
        );
        Ok(())
    } else {
        Err(format!(
            "{} fuzz violation(s) found",
            report.violations.len()
        ))
    }
}

fn mutants_diff_cmd(rest: &[&str]) -> Result<(), String> {
    let base =
        option(rest, "--base")?.ok_or_else(|| format!("--base <ref> is required\n{USAGE}"))?;
    let limit = match option(rest, "--limit")? {
        Some(s) => s
            .parse::<usize>()
            .map_err(|e| format!("invalid --limit `{s}`: {e}"))?,
        None => mutants_diff::DEFAULT_DIFF_LIMIT,
    };
    let root = std::env::current_dir().map_err(|e| e.to_string())?;
    let target_dir = std::env::var("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| root.join("target/diff-mutants"));
    let report = mutants_diff::run(&root, base, limit, &target_dir)?;
    let rendered = serde_json::to_string_pretty(&report).map_err(|e| e.to_string())? + "\n";
    print!("{rendered}");
    for row in &report.rows {
        eprintln!("{row}");
    }
    if report.survived == 0 {
        println!(
            "diff mutants against {base}: {} evaluated ({} caught, {} unviable, {} excused), 0 survived",
            report.mutants_evaluated, report.caught, report.unviable, report.excused
        );
        Ok(())
    } else {
        Err(format!(
            "{} diff mutant(s) survived unexcused; write a killing test or classify in {}",
            report.survived,
            mutants_diff::EQUIVALENT_PATH
        ))
    }
}

fn verify_slice_cmd(rest: &[&str]) -> Result<(), String> {
    let base =
        option(rest, "--base")?.ok_or_else(|| format!("--base <ref> is required\n{USAGE}"))?;
    let iterations = match option(rest, "--iterations")? {
        Some(s) => s
            .parse::<usize>()
            .map_err(|e| format!("invalid --iterations `{s}`: {e}"))?,
        None => fuzz::DEFAULT_ITERATIONS,
    };
    let diff_limit = match option(rest, "--diff-limit")? {
        Some(s) => s
            .parse::<usize>()
            .map_err(|e| format!("invalid --diff-limit `{s}`: {e}"))?,
        None => mutants_diff::DEFAULT_DIFF_LIMIT,
    };
    let root = std::env::current_dir().map_err(|e| e.to_string())?;
    let (report, errors) =
        verify_slice::run(&root, base, iterations, diff_limit, Some(&GLOBAL_ALLOC))?;
    let rendered = serde_json::to_string_pretty(&report).map_err(|e| e.to_string())? + "\n";
    print!("{rendered}");
    for err in &errors {
        eprintln!("{err}");
    }
    // Also check evidence-bearing pins and oracle map directly in the binary.
    check_evidence_tests()?;
    if report.passed() {
        println!("verify-slice against {base}: ALL GATES PASSED");
        Ok(())
    } else {
        Err(format!(
            "verify-slice failed with {} violation(s)",
            errors.len()
        ))
    }
}

fn lookup_cmd(rest: &[&str]) -> Result<(), String> {
    let root = std::env::current_dir().map_err(|e| e.to_string())?;
    let val = match rest {
        ["crate", name, tail @ ..] => {
            let filter = option(tail, "--filter")?;
            tooling_mcp::lookup_crate_api(&root, name, filter)?
        }
        ["symbol", query] => tooling_mcp::lookup_workspace_symbol(&root, query)?,
        ["diagnostics", tail @ ..] => {
            let pkg = option(tail, "-p")?;
            tooling_mcp::lookup_diagnostics(&root, pkg)?
        }
        ["nixos-option", opt] => tooling_mcp::lookup_nixos_option(&root, opt)?,
        ["nixpkgs", attr] => tooling_mcp::lookup_nixpkgs_pkg(&root, attr)?,
        _ => return Err(USAGE.to_string()),
    };
    let rendered = serde_json::to_string_pretty(&val).map_err(|e| e.to_string())? + "\n";
    print!("{rendered}");
    Ok(())
}

fn mcp_cmd(rest: &[&str]) -> Result<(), String> {
    let root = match option(rest, "--root")? {
        Some(dir) => PathBuf::from(dir),
        None => std::env::current_dir().map_err(|e| e.to_string())?,
    };
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    tooling_mcp::serve_mcp_loop(&root, stdin.lock(), stdout.lock())
}
