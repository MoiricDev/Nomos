#!/usr/bin/env python3
"""Independent Lean 4.24.0 axiom, signature, and negative-control auditor for LeonardoFormal."""

from __future__ import annotations

import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

FORMAL_DIR = Path(__file__).resolve().parent
REPO_ROOT = FORMAL_DIR.parents[2]
EXPECTED_TOOLCHAIN = "leanprover/lean4:v4.24.0"
EXPECTED_LEAN_VERSION = "4.24.0"
ALLOWED_KERNEL_AXIOMS = frozenset({"propext", "Classical.choice", "Quot.sound"})

REQUIRED_THEOREMS = (
    "LeonardoFormal.proposal_preserves_authority",
    "LeonardoFormal.commit_sound_at_revision",
    "LeonardoFormal.withdrawal_closure",
    "LeonardoFormal.diff_classifies",
    "LeonardoFormal.lowering_reflects_observables",
)

ISOLATED_CHECKER_LEAN = """\
import LeonardoFormal

-- Exact pinned theorem signatures to detect statement weakening or carrier swaps.
example :
    ∀ (isAuthorized : Nat → Bool) (s s' : LeonardoFormal.FrameState),
      (∀ p : LeonardoFormal.ProposalFrame,
        LeonardoFormal.stepGate isAuthorized s (.proposal p) = some s' →
          s'.authority.specRoot = s.authority.specRoot ∧
          s'.authority.authorizingKeys = s.authority.authorizingKeys ∧
          s'.authority.loweringRegistry = s.authority.loweringRegistry ∧
          s'.authority.gatePolicy = s.authority.gatePolicy) ∧
      (∀ ev : LeonardoFormal.GateEvent,
        LeonardoFormal.stepGate isAuthorized s ev = some s' →
        s'.authority ≠ s.authority →
          ∃ a : LeonardoFormal.AmendmentFrame,
            ev = .amendment a ∧
            a.oldSpecRoot = s.authority.specRoot ∧
            a.signerKey ∈ s.authority.authorizingKeys ∧
            isAuthorized a.signerKey = true) :=
  @LeonardoFormal.proposal_preserves_authority

example :
    ∀ (dag : LeonardoFormal.RevDag), LeonardoFormal.DagInvariant dag →
      ∀ (req : LeonardoFormal.CommitRequest),
        (∀ dag' newNode, LeonardoFormal.admitCommit dag req = some (dag', newNode) →
          newNode.parents = req.expectedParents ∧
          newNode.specRoot = dag.specRoot ∧
          dag.liveSupportAt newNode.supportNode newNode.epoch = true ∧
          (∃ ps, LeonardoFormal.resolveParents dag.nodes req.expectedParents = some ps ∧
            dag.validStep ps newNode = true) ∧
          (∀ pId ∈ newNode.parents,
            ∃ p ∈ dag'.nodes, p.id = pId ∧ p.height < newNode.height) ∧
          LeonardoFormal.DagInvariant dag') ∧
        (∀ ps, LeonardoFormal.resolveParents dag.nodes req.expectedParents = some ps →
          (req.cost + LeonardoFormal.sumCost
              (LeonardoFormal.collectAncestorsRev dag.nodes.reverse req.expectedParents) >
                dag.budgetCap ∨
           LeonardoFormal.noDups
              (req.exclusiveUnit.toList ++
                (LeonardoFormal.collectAncestorsRev dag.nodes.reverse req.expectedParents).filterMap
                  (·.exclusiveUnit)) = false) →
          LeonardoFormal.admitCommit dag req = none) :=
  @LeonardoFormal.commit_sound_at_revision

example :
    ∀ {n : Nat} (dag : LeonardoFormal.SupportDag n),
      (∀ R v, LeonardoFormal.isLive dag R v = true ↔
        (R v = false ∧ ∃ H ∈ dag.groups v, ∀ p ∈ H, LeonardoFormal.isLive dag R p = true)) ∧
      (∀ R R', LeonardoFormal.SubSet R R' →
        LeonardoFormal.SubSet (LeonardoFormal.isLive dag R') (LeonardoFormal.isLive dag R) ∧
        LeonardoFormal.SubSet (LeonardoFormal.closeRevoked dag R)
          (LeonardoFormal.closeRevoked dag R')) ∧
      (∀ R, LeonardoFormal.SubSet R (LeonardoFormal.closeRevoked dag R) ∧
        (∀ v, LeonardoFormal.closeRevoked dag (LeonardoFormal.closeRevoked dag R) v =
          LeonardoFormal.closeRevoked dag R v)) ∧
      (∀ R_old R_new Region,
        LeonardoFormal.IsRevDepClosed dag (LeonardoFormal.revDiff R_old R_new) Region →
        ∀ v, LeonardoFormal.recomputeRegion dag R_old R_new Region v =
          LeonardoFormal.isLive dag R_new v) ∧
      (∀ R_old R_new v,
        LeonardoFormal.recomputeRegion dag R_old R_new
          (LeonardoFormal.revDepRegion dag (LeonardoFormal.revDiff R_old R_new)) v =
          LeonardoFormal.isLive dag R_new v) :=
  @LeonardoFormal.withdrawal_closure

example :
    ∀ {n : Nat} (D O N : Fin n → Bool),
      (∀ qPlus qMinus : Bool,
        (qPlus = true ↔ LeonardoFormal.QPlusExists D O N) →
        (qMinus = true ↔ LeonardoFormal.QMinusExists D O N) →
          (LeonardoFormal.classifyExact qPlus qMinus = .equivalent ↔
            LeonardoFormal.EqOnD D O N) ∧
          (LeonardoFormal.classifyExact qPlus qMinus = .strictRefinement ↔
            LeonardoFormal.StrictRefinementOnD D O N) ∧
          (LeonardoFormal.classifyExact qPlus qMinus = .strictRelaxation ↔
            LeonardoFormal.StrictRelaxationOnD D O N) ∧
          (LeonardoFormal.classifyExact qPlus qMinus = .incomparable ↔
            LeonardoFormal.IncomparableOnD D O N)) ∧
      (∀ rPlus rMinus : LeonardoFormal.QueryOutcome n,
        LeonardoFormal.ValidQPlus D O N rPlus →
        LeonardoFormal.ValidQMinus D O N rMinus →
          (LeonardoFormal.classifyReport rPlus rMinus = .complete .equivalent →
            LeonardoFormal.EqOnD D O N) ∧
          (LeonardoFormal.classifyReport rPlus rMinus = .complete .strictRefinement →
            LeonardoFormal.StrictRefinementOnD D O N) ∧
          (LeonardoFormal.classifyReport rPlus rMinus = .complete .strictRelaxation →
            LeonardoFormal.StrictRelaxationOnD D O N) ∧
          (LeonardoFormal.classifyReport rPlus rMinus = .complete .incomparable →
            LeonardoFormal.IncomparableOnD D O N) ∧
          (∀ incs wP wM,
            LeonardoFormal.classifyReport rPlus rMinus = .inconclusive incs wP wM →
              (.newSubsetOld ∈ incs → ∀ u, D u = true → N u = true → O u = true) ∧
              (.oldSubsetNew ∈ incs → ∀ u, D u = true → O u = true → N u = true) ∧
              (∀ u, wP = some u → D u = true ∧ N u = true ∧ O u = false) ∧
              (∀ u, wM = some u → D u = true ∧ O u = true ∧ N u = false))) :=
  @LeonardoFormal.diff_classifies

example :
    ∀ {nPub : Nat} (e : LeonardoFormal.BoolExpr nPub) (u : Fin nPub → Bool) (b : Bool),
      (∃ z : Fin (LeonardoFormal.lowerExpr e).gates.length → Bool,
        LeonardoFormal.Defs (LeonardoFormal.lowerExpr e) u z ∧
        ∀ z', LeonardoFormal.Defs (LeonardoFormal.lowerExpr e) u z' → z' = z) ∧
      (LeonardoFormal.evalExpr u e = b ↔
        ∃ z : Fin (LeonardoFormal.lowerExpr e).gates.length → Bool,
          LeonardoFormal.Defs (LeonardoFormal.lowerExpr e) u z ∧
          LeonardoFormal.wireVal u z (LeonardoFormal.lowerExpr e).root = b) :=
  @LeonardoFormal.lowering_reflects_observables

#print axioms LeonardoFormal.proposal_preserves_authority
#print axioms LeonardoFormal.commit_sound_at_revision
#print axioms LeonardoFormal.withdrawal_closure
#print axioms LeonardoFormal.diff_classifies
#print axioms LeonardoFormal.lowering_reflects_observables
"""


def sha256_file(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def in_violet_worker() -> bool:
    try:
        cgroup = Path("/proc/self/cgroup").read_text(encoding="utf-8")
    except OSError:
        return False
    return "violet-research.service" in cgroup


def resolve_elan_tool(name: str) -> Path:
    elan_bin = Path.home() / ".elan" / "bin" / name
    if elan_bin.is_file():
        return elan_bin
    found = shutil.which(name)
    if found:
        return Path(found)
    raise FileNotFoundError(f"Could not find required Lean toolchain binary: {name}")


def tool_env() -> dict[str, str]:
    env = os.environ.copy()
    elan_dir = str(Path.home() / ".elan" / "bin")
    path = env.get("PATH", "")
    if elan_dir not in path.split(":"):
        env["PATH"] = f"{elan_dir}:{path}" if path else elan_dir
    return env


def parse_print_axioms(output: str) -> dict[str, list[str]]:
    """Parse Lean 4 `#print axioms` output strictly for every theorem."""
    found: dict[str, list[str]] = {}
    none_re = re.compile(r"^'([^']+)' does not depend on any axioms\s*$")
    deps_re = re.compile(r"^'([^']+)' depends on axioms:\s*\[([^\]]*)\]\s*$")

    # Normalize multiline bracketed axiom lists if Lean wraps long lists.
    lines = output.splitlines()
    merged: list[str] = []
    buf: str | None = None
    for raw in lines:
        if buf is not None:
            buf += " " + raw.strip()
            if "]" in raw:
                merged.append(buf)
                buf = None
        elif "depends on axioms:" in raw and "]" not in raw:
            buf = raw.strip()
        else:
            merged.append(raw)
    if buf is not None:
        merged.append(buf)

    for line in merged:
        stripped = line.strip()
        m_none = none_re.match(stripped)
        if m_none:
            found[m_none.group(1)] = []
            continue
        m_deps = deps_re.match(stripped)
        if m_deps:
            raw_items = [item.strip() for item in m_deps.group(2).split(",") if item.strip()]
            found[m_deps.group(1)] = raw_items
    return found


def audit_project(project_dir: Path, lake_bin: Path, env: dict[str, str]) -> dict[str, object]:
    """Build a Lean project offline and run the isolated signature + axiom checker."""
    failures: list[str] = []

    toolchain_file = project_dir / "lean-toolchain"
    if not toolchain_file.is_file():
        failures.append("missing lean-toolchain")
        toolchain_val = None
    else:
        toolchain_val = toolchain_file.read_text(encoding="utf-8").strip()
        if toolchain_val != EXPECTED_TOOLCHAIN:
            failures.append(
                f"unexpected lean-toolchain '{toolchain_val}' (expected '{EXPECTED_TOOLCHAIN}')"
            )

    build_proc = subprocess.run(
        [str(lake_bin), "--dir", str(project_dir), "build"],
        capture_output=True,
        text=True,
        env=env,
    )
    build_output = (build_proc.stdout or "") + "\n" + (build_proc.stderr or "")
    if build_proc.returncode != 0:
        failures.append(f"lake build failed with exit code {build_proc.returncode}")
    if "uses 'sorry'" in build_output or "sorryAx" in build_output:
        failures.append("lake build emitted sorry usage warning")

    axioms_by_theorem: dict[str, list[str]] = {}
    checker_output = ""
    checker_rc: int | None = None

    if build_proc.returncode == 0:
        with tempfile.TemporaryDirectory(prefix="leonardo_axiom_check_") as tmpdir:
            checker_path = Path(tmpdir) / "AuditCheck.lean"
            checker_path.write_text(ISOLATED_CHECKER_LEAN, encoding="utf-8")
            check_proc = subprocess.run(
                [str(lake_bin), "--dir", str(project_dir), "env", "lean", str(checker_path)],
                capture_output=True,
                text=True,
                env=env,
            )
            checker_rc = check_proc.returncode
            checker_output = (check_proc.stdout or "") + (check_proc.stderr or "")
            if check_proc.returncode != 0:
                failures.append(f"isolated checker failed with exit code {check_proc.returncode}")
            if "uses 'sorry'" in checker_output:
                failures.append("isolated checker emitted sorry warning")

            axioms_by_theorem = parse_print_axioms(checker_output)
            for thm in REQUIRED_THEOREMS:
                if thm not in axioms_by_theorem:
                    failures.append(f"missing #print axioms output for {thm}")
                    continue
                axioms = axioms_by_theorem[thm]
                disallowed = [ax for ax in axioms if ax not in ALLOWED_KERNEL_AXIOMS]
                if disallowed:
                    failures.append(f"{thm} depends on disallowed axioms: {disallowed}")

    return {
        "passed": len(failures) == 0,
        "failures": failures,
        "toolchain": toolchain_val,
        "build_returncode": build_proc.returncode,
        "build_output": build_output.strip(),
        "checker_returncode": checker_rc,
        "checker_output": checker_output.strip(),
        "axioms": axioms_by_theorem,
    }


def copy_clean_project(src_dir: Path, dst_dir: Path) -> None:
    """Copy clean Lean source files (without .lake build cache) into a fresh temp copy."""
    for rel in ("lean-toolchain", "lakefile.toml", "LeonardoFormal.lean"):
        shutil.copy2(src_dir / rel, dst_dir / rel)
    shutil.copytree(src_dir / "LeonardoFormal", dst_dir / "LeonardoFormal")


def run_negative_control_mutated_statement(
    src_dir: Path, lake_bin: Path, env: dict[str, str]
) -> dict[str, object]:
    """Negative Control 1: mutate a theorem statement to a false claim in a temp copy."""
    with tempfile.TemporaryDirectory(prefix="leonardo_nc1_mutated_") as tmpdir:
        copy_dir = Path(tmpdir) / "formal"
        copy_dir.mkdir(parents=True, exist_ok=True)
        copy_clean_project(src_dir, copy_dir)

        target = copy_dir / "LeonardoFormal" / "Authority.lean"
        original = target.read_text(encoding="utf-8")
        needle = "s'.authority.specRoot = s.authority.specRoot ∧"
        replacement = "s'.authority.specRoot ≠ s.authority.specRoot ∧"
        if needle not in original:
            raise RuntimeError("failed to locate Authority.lean mutation target for NC1")
        target.write_text(original.replace(needle, replacement, 1), encoding="utf-8")

        result = audit_project(copy_dir, lake_bin, env)
        return {
            "name": "mutated_false_statement",
            "rejected_as_expected": not result["passed"],
            "audit_result": result,
        }


def run_negative_control_sorry_proof(
    src_dir: Path, lake_bin: Path, env: dict[str, str]
) -> dict[str, object]:
    """Negative Control 2: taint a theorem proof with `by sorry` in a temp copy."""
    with tempfile.TemporaryDirectory(prefix="leonardo_nc2_sorry_") as tmpdir:
        copy_dir = Path(tmpdir) / "formal"
        copy_dir.mkdir(parents=True, exist_ok=True)
        copy_clean_project(src_dir, copy_dir)

        target = copy_dir / "LeonardoFormal" / "Withdrawal.lean"
        original = target.read_text(encoding="utf-8")
        start_marker = "theorem withdrawal_closure"
        end_marker = "section DiamondCounterexample"
        s_idx = original.index(start_marker)
        e_idx = original.index(end_marker, s_idx)
        by_idx = original.index(":= by", s_idx, e_idx)
        mutated = original[:by_idx] + ":= by\n  sorry\n\n" + original[e_idx:]
        target.write_text(mutated, encoding="utf-8")

        result = audit_project(copy_dir, lake_bin, env)
        sorry_detected = "sorryAx" in result["axioms"].get(
            "LeonardoFormal.withdrawal_closure", []
        )
        return {
            "name": "sorry_tainted_proof",
            "rejected_as_expected": (not result["passed"]) and sorry_detected,
            "sorryAx_detected": sorry_detected,
            "audit_result": result,
        }


def collect_source_hashes(project_dir: Path, lean_bin: Path, lake_bin: Path) -> dict[str, str]:
    hashes: dict[str, str] = {}
    for path in sorted(
        [
            project_dir / "lean-toolchain",
            project_dir / "lakefile.toml",
            project_dir / "LeonardoFormal.lean",
            *sorted((project_dir / "LeonardoFormal").glob("*.lean")),
        ]
    ):
        hashes[str(path.relative_to(REPO_ROOT))] = sha256_file(path)
    hashes["tool:lean"] = sha256_file(lean_bin)
    hashes["tool:lake"] = sha256_file(lake_bin)
    return hashes


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--project-dir",
        type=Path,
        default=FORMAL_DIR,
        help="Path to the Lean Lake project directory",
    )
    parser.add_argument(
        "--json-out",
        type=Path,
        default=None,
        help="Optional path to write structured JSON audit output",
    )
    parser.add_argument(
        "--via-run-cpu",
        action="store_true",
        help="Re-exec this script via workflow/run-queued when invoked outside the worker",
    )
    args = parser.parse_args()

    if args.via_run_cpu:
        if in_violet_worker():
            print("ERROR: already inside violet-research.service; omit --via-run-cpu", file=sys.stderr)
            return 2
        run_queued = REPO_ROOT / "workflow" / "run-queued"
        cmd = [str(run_queued), "--", sys.executable, "-B", str(Path(__file__).resolve()),
               "--project-dir", str(args.project_dir)]
        if args.json_out is not None:
            cmd.extend(["--json-out", str(args.json_out)])
        return subprocess.run(cmd).returncode

    project_dir = args.project_dir.resolve()
    env = tool_env()
    lean_bin = resolve_elan_tool("lean")
    lake_bin = resolve_elan_tool("lake")

    lean_ver_proc = subprocess.run([str(lean_bin), "--version"], capture_output=True, text=True, env=env)
    lean_version = lean_ver_proc.stdout.strip()
    if lean_ver_proc.returncode != 0 or EXPECTED_LEAN_VERSION not in lean_version:
        print(f"ERROR: unexpected Lean version: {lean_version!r}", file=sys.stderr)
        return 1

    lake_ver_proc = subprocess.run([str(lake_bin), "--version"], capture_output=True, text=True, env=env)
    lake_version = lake_ver_proc.stdout.strip()

    primary = audit_project(project_dir, lake_bin, env)
    nc1 = run_negative_control_mutated_statement(project_dir, lake_bin, env)
    nc2 = run_negative_control_sorry_proof(project_dir, lake_bin, env)

    all_passed = bool(
        primary["passed"] and nc1["rejected_as_expected"] and nc2["rejected_as_expected"]
    )
    report = {
        "audited_at": datetime.now(timezone.utc).isoformat(timespec="seconds"),
        "in_violet_worker": in_violet_worker(),
        "project_dir": str(project_dir),
        "lean_version": lean_version,
        "lake_version": lake_version,
        "allowed_axioms": sorted(ALLOWED_KERNEL_AXIOMS),
        "source_hashes": collect_source_hashes(project_dir, lean_bin, lake_bin),
        "primary_audit": primary,
        "negative_controls": [nc1, nc2],
        "overall_passed": all_passed,
    }

    if args.json_out is not None:
        args.json_out.parent.mkdir(parents=True, exist_ok=True)
        args.json_out.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")

    print(f"Lean: {lean_version}")
    print(f"Lake: {lake_version}")
    print(f"In violet-research.service worker: {report['in_violet_worker']}")
    print("Primary Axiom Audit:")
    for thm in REQUIRED_THEOREMS:
        axs = primary["axioms"].get(thm)
        print(f"  - {thm}: {axs}")
    print(f"Primary audit status: {'PASSED' if primary['passed'] else 'FAILED'}")
    if primary["failures"]:
        for err in primary["failures"]:
            print(f"  FAILURE: {err}")
    print(
        f"Negative Control 1 (mutated_false_statement): "
        f"{'REJECTED AS EXPECTED' if nc1['rejected_as_expected'] else 'UNEXPECTEDLY PASSED'} "
        f"(failures={nc1['audit_result']['failures']})"
    )
    print(
        f"Negative Control 2 (sorry_tainted_proof): "
        f"{'REJECTED AS EXPECTED' if nc2['rejected_as_expected'] else 'UNEXPECTEDLY PASSED'} "
        f"(sorryAx={nc2['sorryAx_detected']}, failures={nc2['audit_result']['failures']})"
    )
    print(f"Overall audit result: {'PASS' if all_passed else 'FAIL'}")

    return 0 if all_passed else 1


if __name__ == "__main__":
    raise SystemExit(main())
