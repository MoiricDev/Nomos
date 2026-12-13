"""Reconcile Violet's local evidence and build or verify the offline SQLite index."""
import argparse
from datetime import date
from graphlib import TopologicalSorter
from hashlib import sha256
import json
import os
from pathlib import Path
import sqlite3
from tempfile import TemporaryDirectory

try:
    from knowledge.snapshot import NAMES, SOURCE, by_id, reconcile, references, require
except ImportError:
    from snapshot import NAMES, SOURCE, by_id, reconcile, references, require

ROOT = SOURCE.parent
KB = ROOT / "knowledge"
OUTPUT = KB / "violet.sqlite3"
IMPORT = "source/" + NAMES["post-ar-kb.json"]
REVIEW = "knowledge/review.json"
PLAN = "experiments/README.md"
LEDGER = "workflow/ledger.json"
POLICY = "workflow/policy.json"
RECORDS_MANIFEST = "knowledge/records/manifest.json"
LINEAGE_DAG_RELATIONS = {"supersedes", "invalidates", "falsifies"}


def insert(db, table, rows):
    if rows:
        fields = list(rows[0])
        columns = ", ".join(fields)
        params = ", ".join(":" + field for field in fields)
        db.executemany(f"INSERT INTO {table} ({columns}) VALUES ({params})", rows)


def _normalize_policies(policy):
    if isinstance(policy, list):
        require(policy, "Resource policy list cannot be empty")
        policies = policy
    else:
        policies = [policy, *policy.get("additional_revisions", [])]
    seen = set()
    for p in policies:
        rev = p["revision"]
        require(rev not in seen, f"Duplicate policy revision: {rev}")
        seen.add(rev)
    return policies


def load_workflow(db, experiments, tasks, policy):
    fields = ("revision", "effective_date", "ram_bytes", "vram_bytes", "swap_bytes",
              "cpu_quota", "max_workers", "gpu_qualification")
    policies = _normalize_policies(policy)
    insert(db, "resource_policy", [{k: p[k] for k in fields} for p in policies])
    default_revision = policies[0]["revision"]
    valid_revisions = {p["revision"] for p in policies}

    require({t["study"] for t in tasks} == experiments.keys(), "Ledger does not cover all studies")
    states = {"ready", "in_progress", "waiting", "blocked", "pilot_verified", "complete", "not_promoted", "inconclusive"}
    for position, task in enumerate(tasks, 1):
        key = task["study"]
        require(task["prerequisites"] == references(experiments[key]["dependencies"]), f"Prerequisites of {key}")
        require(task["state"] in states, f"Unknown state for {key}")
        require(all(task[k].strip() for k in ("owner", "model", "acceptance", "next_action", "work_window")),
                f"Incomplete handoff for {key}")
        if task["state"] in {"pilot_verified", "complete", "not_promoted", "inconclusive"}:
            require(task["evidence"] and task.get("outcome"), f"Missing result or evidence for {key}")
        policy_revision = task.get("policy_revision", default_revision)
        require(policy_revision in valid_revisions, f"Unknown policy_revision {policy_revision} for {key}")
        card = task.get("active_card", {})
        db.execute(
            "INSERT INTO queue VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
            (
                position, key, task["work_window"], task["state"], task["next_action"],
                task["owner"], task["model"], task["acceptance"],
                *(card.get(k) for k in ("question", "baseline", "metrics", "falsifier", "device")),
                task.get("outcome"), policy_revision,
            ),
        )
        db.executemany("INSERT INTO study_evidence VALUES (?,?)", [(key, p) for p in task["evidence"]])
    return valid_revisions


def _load_records_manifest(base_root):
    manifest_rel = RECORDS_MANIFEST
    manifest_file = base_root / manifest_rel
    require(manifest_file.is_file(), f"Missing records manifest: {manifest_rel}")
    manifest = json.loads(manifest_file.read_text())
    shards_spec = manifest.get("shards")
    require(isinstance(shards_spec, list), "Records manifest must define a 'shards' list")
    records_dir = (base_root / "knowledge" / "records").resolve()

    loaded_shards = []
    seen_paths = set()
    for entry in shards_spec:
        rel = entry["path"] if isinstance(entry, dict) else entry
        require(isinstance(rel, str) and rel.startswith("knowledge/records/"), f"Invalid shard path: {rel}")
        require(rel not in seen_paths, f"Duplicate shard in manifest: {rel}")
        seen_paths.add(rel)
        shard_path = (base_root / rel).resolve()
        require(shard_path.is_relative_to(records_dir) and shard_path.is_file(), f"Missing or unsafe shard: {rel}")
        raw = shard_path.read_bytes()
        digest = sha256(raw).hexdigest()
        if isinstance(entry, dict):
            if "sha256" in entry:
                require(digest == entry["sha256"], f"Shard sha256 mismatch: {rel}")
            if "bytes" in entry:
                require(len(raw) == entry["bytes"], f"Shard size mismatch: {rel}")
        loaded_shards.append((rel, shard_path, json.loads(raw.decode())))
    return manifest_file, loaded_shards


def _ingest_shards(db, loaded_shards, experiments, valid_revisions, seen_record_ids, supersession_dag, edges):
    attempt_cols = (
        "attempt_id", "study", "host_profile", "policy_revision", "git_sha",
        "input_sha256", "evaluator_sha256", "terminal_status", "receipt_path", "fabric_row",
    )
    cell_cols = (
        "attempt_id", "arm_id", "fit_id", "cohort_id", "stratum_id", "budget_id",
        "metric_id", "value", "denominator",
    )
    analysis_cols = (
        "analysis_id", "study", "challenger_arm", "control_arm", "cohort_id",
        "cluster_unit", "n_clusters", "budget_id", "estimand", "point_delta",
        "ci95_low", "ci95_high", "p_value", "multiplicity_family",
        "canonical_status", "disposition",
    )
    lineage_cols = (
        "edge_id", "seq_order", "as_of", "actor", "source_id", "source_kind",
        "relation", "target_id", "target_kind", "target_disposition",
        "reason", "reopen_trigger", "evidence_path",
    )
    group_cols = ("group_id", "record_id", "rationale")
    member_cols = ("group_id", "premise_id")
    bundle_cols = (
        "bundle_id", "logical_path", "tier", "custody_class", "exclusive_bytes",
        "shared_hardlink_bytes", "bundle_sha256", "manifest_sha256", "remote_uri",
        "remote_object_id", "restore_verified_at", "evicted_at", "status",
    )

    seen_attempts = set()
    seen_cell_pks = set()
    seen_seq_orders = set()
    seen_groups = {}
    seen_member_pks = set()
    seen_bundles = set()
    seen_curated_derived = set()
    seen_sup_groups = set()
    seen_overlays = set()

    all_attempts = []
    all_cells = []
    all_analyses = []
    all_lineage = []
    all_groups = []
    all_members = []
    all_bundles = []
    raw_curated_derived = []
    raw_sup_groups = []
    raw_overlays = []

    for rel, _, shard in loaded_shards:
        for row in shard.get("attempts", []):
            aid = row["attempt_id"]
            require(aid not in seen_attempts, f"Duplicate attempt_id: {aid}")
            require(row["study"] in experiments, f"Attempt {aid} references unknown study {row['study']}")
            require(row["policy_revision"] in valid_revisions, f"Attempt {aid} unknown policy {row['policy_revision']}")
            seen_attempts.add(aid)
            all_attempts.append({k: row.get(k) for k in attempt_cols})

        for row in shard.get("metric_cells", []):
            pk = tuple(row.get(k) for k in cell_cols[:7])
            require(all(v is not None for v in pk), f"NULL primary key component in metric_cells: {pk}")
            require(pk not in seen_cell_pks, f"Duplicate metric_cell PK: {pk}")
            require(row["attempt_id"] in seen_attempts, f"metric_cell references unknown attempt {row['attempt_id']}")
            val = row.get("value")
            require(type(val) in (int, float), f"metric_cell value must be numeric: {pk}")
            seen_cell_pks.add(pk)
            all_cells.append({k: row.get(k) for k in cell_cols})

        for row in shard.get("analyses", []):
            aid = row["analysis_id"]
            require("\n" not in aid, f"Newline forbidden in record ID: {aid}")
            require(aid not in seen_record_ids, f"Duplicate record/analysis ID: {aid}")
            require(row["study"] in experiments, f"Analysis {aid} references unknown study {row['study']}")
            seen_record_ids.add(aid)
            db.execute("INSERT INTO records VALUES (?,?,?)", (aid, "analysis", rel))
            all_analyses.append({k: row.get(k) for k in analysis_cols})

        for row in shard.get("epistemic_lineage", []):
            eid = row["edge_id"]
            seq = row["seq_order"]
            require("\n" not in eid, f"Newline forbidden in record ID: {eid}")
            require(eid not in seen_record_ids, f"Duplicate record/lineage ID: {eid}")
            require(type(seq) is int, f"Lineage seq_order must be integer: {eid}")
            require(seq not in seen_seq_orders, f"Duplicate lineage seq_order: {seq}")
            require(date.fromisoformat(row["as_of"]).isoformat() == row["as_of"], f"Invalid lineage date: {eid}")
            seen_record_ids.add(eid)
            seen_seq_orders.add(seq)
            db.execute("INSERT INTO records VALUES (?,?,?)", (eid, "lineage", rel))
            clean = {k: row.get(k) for k in lineage_cols}
            all_lineage.append(clean)
            if clean["relation"] in LINEAGE_DAG_RELATIONS:
                supersession_dag.setdefault(clean["source_id"], set()).add(clean["target_id"])

        for row in shard.get("support_groups", []):
            gid = row["group_id"]
            rid = row["record_id"]
            require("\n" not in gid and "\n" not in rid, f"Newline forbidden in support_group: {gid}")
            require(gid not in seen_groups, f"Duplicate support group_id: {gid}")
            require(rid in seen_record_ids, f"support_group {gid} references unknown record {rid}")
            seen_groups[gid] = rid
            all_groups.append({k: row.get(k) for k in group_cols})

        for row in shard.get("support_group_members", []):
            gid = row["group_id"]
            pid = row["premise_id"]
            require(gid in seen_groups, f"support_group_member references unknown group {gid}")
            require(pid in seen_record_ids, f"support_group_member references unknown premise {pid}")
            pk = (gid, pid)
            require(pk not in seen_member_pks, f"Duplicate support_group_member: {pk}")
            seen_member_pks.add(pk)
            all_members.append({k: row.get(k) for k in member_cols})

        for item in shard.get("curated_derived_records", []):
            rid = item["record_id"] if isinstance(item, dict) else item
            require(rid not in seen_curated_derived, f"Duplicate curated_derived_records: {rid}")
            seen_curated_derived.add(rid)
            raw_curated_derived.append({"record_id": rid, "shard_origin": rel})

        for row in shard.get("superseded_support_groups", []):
            gid = row["group_id"]
            require(gid not in seen_sup_groups, f"Duplicate superseded_support_groups: {gid}")
            seen_sup_groups.add(gid)
            raw_sup_groups.append({
                "group_id": gid,
                "replacement_group_id": row.get("replacement_group_id"),
                "reason": row["reason"],
                "shard_origin": rel,
            })

        for row in shard.get("record_overlays", []):
            rid = row["record_id"]
            require(rid not in seen_overlays, f"Duplicate record_overlays: {rid}")
            require(date.fromisoformat(row["as_of"]).isoformat() == row["as_of"], f"Invalid overlay date: {rid}")
            seen_overlays.add(rid)
            raw_overlays.append({
                "record_id": rid,
                "scoped_note": row["scoped_note"],
                "effective_summary": row.get("effective_summary"),
                "effective_control_arm": row.get("effective_control_arm"),
                "effective_estimand": row.get("effective_estimand"),
                "effective_canonical_status": row.get("effective_canonical_status"),
                "clear_point_delta": int(bool(row.get("clear_point_delta", 0))),
                "effective_point_delta": row.get("effective_point_delta"),
                "clear_ci95_low": int(bool(row.get("clear_ci95_low", 0))),
                "effective_ci95_low": row.get("effective_ci95_low"),
                "clear_ci95_high": int(bool(row.get("clear_ci95_high", 0))),
                "effective_ci95_high": row.get("effective_ci95_high"),
                "as_of": row["as_of"],
                "shard_origin": rel,
            })

        for row in shard.get("storage_bundles", []):
            bid = row["bundle_id"]
            require(bid not in seen_bundles, f"Duplicate storage bundle_id: {bid}")
            seen_bundles.add(bid)
            all_bundles.append({k: row.get(k) for k in bundle_cols})

    for row in raw_curated_derived:
        require(row["record_id"] in seen_record_ids, f"curated_derived_records unknown record {row['record_id']}")
    for row in raw_sup_groups:
        require(row["group_id"] in seen_groups, f"superseded_support_groups unknown group {row['group_id']}")
        rep = row["replacement_group_id"]
        require(rep is None or rep in seen_groups, f"superseded_support_groups unknown replacement {rep}")
    for row in raw_overlays:
        require(row["record_id"] in seen_record_ids, f"record_overlays unknown record {row['record_id']}")

    # Enforce DAG acyclicity on supersession, effective support groups, and ordinary edge endpoints.
    list(TopologicalSorter(supersession_dag).static_order())
    combined_dep_dag = {}
    for member in all_members:
        gid = member["group_id"]
        if gid in seen_sup_groups:
            continue
        owner = seen_groups[gid]
        combined_dep_dag.setdefault(owner, set()).add(member["premise_id"])
    for e in edges:
        combined_dep_dag.setdefault(e["id"], set()).update((e["source"], e["target"]))
    list(TopologicalSorter(combined_dep_dag).static_order())

    insert(db, "attempts", all_attempts)
    insert(db, "metric_cells", all_cells)
    insert(db, "analyses", all_analyses)
    insert(db, "epistemic_lineage", all_lineage)
    insert(db, "support_groups", all_groups)
    insert(db, "superseded_support_groups", raw_sup_groups)
    insert(db, "support_group_members", all_members)
    insert(db, "storage_bundles", all_bundles)
    insert(db, "curated_derived_records", raw_curated_derived)
    insert(db, "record_overlays", raw_overlays)


def check_search_membership(db):
    rec_count = db.execute("SELECT count(*) FROM records").fetchone()
    for tbl in ("search", "historical_search"):
        require(rec_count == db.execute(f"SELECT count(*) FROM {tbl}").fetchone(),
                f"{tbl} index membership mismatch")
        missing = db.execute(f"SELECT id FROM records EXCEPT SELECT id FROM {tbl}").fetchall()
        require(not missing, f"Records missing from {tbl} index: {missing[:5]}")
        extra = db.execute(f"SELECT id FROM {tbl} EXCEPT SELECT id FROM records").fetchall()
        require(not extra, f"{tbl} rows missing from records table: {extra[:5]}")


def populate(db, root=None):
    base_root = Path(root) if root is not None else ROOT
    base_kb = base_root / "knowledge"
    base_source = base_root / "source"
    graph = reconcile(base_source)
    review = json.loads((base_root / REVIEW).read_text())
    tasks = json.loads((base_root / LEDGER).read_text())
    policy = json.loads((base_root / POLICY).read_text())
    manifest_file, loaded_shards = _load_records_manifest(base_root)

    db.executescript((base_kb / "schema.sql").read_text())
    local_cards = review["experiments"]
    experiments = by_id([*graph["experiments"], *(card["experiment"] for card in local_cards)])
    dependencies = {key: references(card["dependencies"]) for key, card in experiments.items()}
    for key, required in dependencies.items():
        require(len(set(required)) == len(required) and set(required) <= experiments.keys(),
                f"Invalid prerequisites for {key}")
    list(TopologicalSorter(dependencies).static_order())
    local_sources = {s["url"] for s in review["sources"] if not s["url"].startswith("https://")}
    docs = {PLAN, LEDGER, POLICY, "research/workstation.md", "experiments/X-00/README.md", "experiments/X-01/README.md", "experiments/X-02/README.md",
            "experiments/X-02/families/README.md", "experiments/X-14/qualification/README.md",
            "experiments/X-09/README.md", "experiments/X-10/README.md", "experiments/X-11/README.md",
            "experiments/model-comparisons/README.md",
            "experiments/X-14/qualification/exploratory/README.md", "workflow/README.md",
            "source/" + NAMES["post-ar-experiment-plan.md"], *local_sources,
            *(card["origin"] for card in local_cards)}
    evidence = {p for t in tasks for p in t["evidence"]}
    require(all((base_root / p).resolve().is_relative_to(base_root) for p in evidence), "Evidence path outside Violet")
    require(all((base_root / p).resolve().is_relative_to(base_root) for p in docs), "Document path outside Violet")
    shard_paths = {p for _, p, _ in loaded_shards} | {manifest_file}
    inputs = ({base_root / path for path in [*docs, REVIEW, *evidence]}
              | {base_source / n for n in [*NAMES.values(), "Post-AR Manifest.json"]}
              | shard_paths)
    for path in sorted(inputs):
        data = path.read_bytes()
        relative = path.relative_to(base_root).as_posix()
        digest = sha256(data).hexdigest()
        if relative in review["pinned_receipts"]:
            require(digest == review["pinned_receipts"][relative], f"Reviewed observation changed: {relative}")
        db.execute("INSERT INTO files VALUES (?,?,?)", (relative, len(data), digest))
        if relative in docs:
            db.execute("INSERT INTO documents VALUES (?,?)", (relative, data.decode()))
    db.execute("INSERT INTO metadata VALUES (?,?)", ("import_schema", json.dumps(graph["schema"])))
    db.execute("INSERT INTO metadata VALUES (?,?)", ("review_date", review["as_of"]))
    require(review["pinned_receipts"].keys() <= local_sources, "Reviewed observation missing from source registry")

    extra_sources = review["sources"]
    nodes = list(graph["nodes"])
    for source in extra_sources:
        nodes.append(dict(id=source["id"], type="Source", title=source["title"], domain="Sources",
                          epistemic=source["kind"], summary=source["scope"], source_ids=source["url"],
                          priority=None, status="indexed"))
    edges = list(graph["edges"])
    origins = {s["id"]: REVIEW for s in extra_sources}
    for edge in review.get("edges", []):
        origins[edge["id"]] = REVIEW
        edges.append(edge)
    decision_entries = review.get("decisions", [])
    decisions = [*graph["decisions"], *(entry["decision"] for entry in decision_entries)]
    decision_ids = set(by_id(decisions))
    supersession = {}
    for entry in decision_entries:
        decision = entry["decision"]
        key = decision["id"]
        previous = entry.get("supersedes")
        require(previous is None or previous in decision_ids, f"Unknown superseded decision: {key}")
        supersession[key] = {previous} if previous else set()
        require(date.fromisoformat(entry["as_of"]).isoformat() == entry["as_of"],
                f"Invalid decision date: {key}")
        require(entry["findings"], f"Decision lacks observations: {key}")
        origins[key] = REVIEW
        nodes.append(dict(id=key, type="Decision", title=decision["topic"], domain="Research",
                          epistemic="dated decision", summary=" ".join(
                              decision[k] for k in ("preferred", "rationale", "pivot_trigger")),
                          source_ids=";".join(entry["sources"]), priority=None, status=decision["status"]))
    list(TopologicalSorter(supersession).static_order())
    for card in local_cards:
        study = card["experiment"]
        key = study["id"]
        origins[key] = card["origin"]
        nodes.append(dict(id=key, type="Experiment", title=study["question"], domain="Research",
                          epistemic="proposed", summary=study["treatment"], source_ids=";".join(card["sources"]),
                          priority=study["priority"], status=study["status"]))
        for prerequisite in dependencies[key]:
            edge_id = f"V-REQ-{key}-{prerequisite}"
            origins[edge_id] = REVIEW
            edges.append(dict(id=edge_id, source=key, predicate="requires", target=prerequisite,
                              rationale="Prerequisite in the local study registry.", source_ids="",
                              epistemic="proposed"))

    seen_record_ids = set()
    for kind, rows in (("node", nodes), ("edge", edges), ("finding", review["findings"])):
        for row in rows:
            rid = row["id"]
            require(rid not in seen_record_ids, f"Duplicate record ID across kinds: {rid}")
            seen_record_ids.add(rid)
            origin = REVIEW if kind == "finding" else origins.get(rid, IMPORT)
            db.execute("INSERT INTO records VALUES (?,?,?)", (rid, kind, origin))
    insert(db, "nodes", nodes)
    insert(db, "edges", edges)
    for table in ("claims", "roadmap", "hardware"):
        insert(db, table, graph[table])
    insert(db, "decisions", decisions)
    insert(db, "sources", graph["source_registry"] + extra_sources)
    insert(db, "experiments", list(experiments.values()))
    valid_revisions = load_workflow(db, experiments, tasks, policy)

    citations = set()
    for row in [*nodes, *edges, *graph["claims"], *graph["hardware"]]:
        if row.get("type") != "Source":
            citations.update((row["id"], s) for s in references(row["source_ids"]))
    for finding in review["findings"]:
        key = finding["id"]
        db.execute("INSERT INTO findings VALUES (?,?,?,?,?)",
                   (key, finding["as_of"], finding["basis"], finding["statement"], finding["limitation"]))
        citations.update((key, s) for s in finding["sources"])
        db.executemany("INSERT INTO finding_subjects VALUES (?,?)", [(key, s) for s in finding["subjects"]])
    for entry in decision_entries:
        key = entry["decision"]["id"]
        db.execute("INSERT INTO decision_ledger VALUES (?,?,?)", (key, entry["as_of"], entry.get("supersedes")))
        db.executemany("INSERT INTO decision_findings VALUES (?,?)", [(key, f) for f in entry["findings"]])
    db.executemany("INSERT INTO citations VALUES (?,?)", sorted(citations))

    _ingest_shards(db, loaded_shards, experiments, valid_revisions, seen_record_ids, supersession, edges)

    db.executescript("""
        INSERT INTO search
            SELECT n.id, n.type, printf('%s [%s; %s] %s %s. %s. %s%s', n.id,
                                        CASE WHEN r.origin LIKE 'source/%' THEN 'Drive snapshot' ELSE 'Local registry' END,
                                        n.epistemic, n.status,
                                        n.title, n.summary, n.source_ids,
                                        coalesce(' [Scoped overlay ' || n.overlay_as_of || ': ' || n.scoped_note || ']', ''))
            FROM effective_nodes n JOIN records r ON r.id=n.id
            WHERE n.type NOT IN ('Claim','Experiment');
        INSERT INTO search
            SELECT id, 'Active study', printf('%s [%s] %s. %s. %s. Result: %s. Gate: %s. Next: %s. '
                || 'Policy %s: %d RAM bytes, %d VRAM bytes. CPU quota: %s.',
                id, current_position, family, question, work_window, coalesce(outcome,'No result recorded'),
                decision_gate, next_decision,
                policy_revision, ram_bytes, vram_bytes, coalesce(cpu_quota,'none')) FROM study_plan;
        INSERT INTO search
            SELECT c.id, 'Claim assessment',
                   c.id || ' [Claim] Imported verdict: ' || c.verdict || '. ' || c.assessment ||
                   ' Implication: ' || c.implication || ' Proposition assessed: ' || c.statement ||
                   coalesce(' [Scoped overlay ' || ro.as_of || ': ' || ro.scoped_note || ']', '')
            FROM claims c
            LEFT JOIN record_overlays ro ON ro.record_id = c.id;
        INSERT INTO search
            SELECT e.id, 'Relationship', printf('%s [%s; %s] %s %s %s. %s. %s',
                e.id, CASE WHEN r.origin LIKE 'source/%' THEN 'Drive snapshot' ELSE 'Local registry' END,
                e.epistemic, e.source, e.predicate, e.target, e.rationale, e.source_ids)
            FROM edges e JOIN records r ON r.id=e.id;
        INSERT INTO search
            SELECT f.id, 'Finding',
                   f.id || ' [Finding] ' || f.as_of || ' ' || f.basis || ' — ' || f.statement ||
                   ' Scope: ' || f.limitation ||
                   coalesce(' [Scoped overlay ' || ro.as_of || ': ' || ro.scoped_note || ']', '')
            FROM findings f
            LEFT JOIN record_overlays ro ON ro.record_id = f.id;
        INSERT INTO search
            SELECT a.analysis_id, 'Analysis',
                   printf('%s [%s; %s/%s] %s vs %s (%s, n=%d %s, budget=%s): %s. delta=%s CI95=[%s,%s] p=%s family=%s%s',
                          a.analysis_id, a.study, a.canonical_status, a.disposition,
                          a.challenger_arm, a.control_arm, a.cohort_id, a.n_clusters, a.cluster_unit,
                          a.budget_id, a.estimand,
                          CASE WHEN a.point_delta IS NULL THEN 'n/a' ELSE printf('%.6g', a.point_delta) END,
                          CASE WHEN a.ci95_low IS NULL THEN 'n/a' ELSE printf('%.6g', a.ci95_low) END,
                          CASE WHEN a.ci95_high IS NULL THEN 'n/a' ELSE printf('%.6g', a.ci95_high) END,
                          CASE WHEN a.p_value IS NULL THEN 'n/a' ELSE printf('%.6g', a.p_value) END,
                          coalesce(a.multiplicity_family, 'none'),
                          coalesce(' [Scoped overlay ' || a.overlay_as_of || ': ' || a.scoped_note || ']', ''))
            FROM effective_analyses a;
        INSERT INTO search
            SELECT edge_id, 'Lineage',
                   printf('%s [seq=%d %s %s] %s %s %s (%s): %s. Reopen: %s. Evidence: %s',
                          edge_id, seq_order, as_of, actor,
                          source_id, relation, target_id, target_disposition,
                          reason, coalesce(reopen_trigger, 'none'), coalesce(evidence_path, 'none'))
            FROM epistemic_lineage;
        INSERT INTO historical_search
            SELECT n.id, n.type, printf('%s [%s; %s] %s %s. %s. %s', n.id,
                                        CASE WHEN r.origin LIKE 'source/%' THEN 'Drive snapshot' ELSE 'Local registry' END,
                                        n.epistemic, n.status,
                                        n.title, n.summary, n.source_ids)
            FROM nodes n JOIN records r ON r.id=n.id
            WHERE n.type NOT IN ('Claim','Experiment');
        INSERT INTO historical_search
            SELECT id, 'Active study', printf('%s [%s] %s. %s. %s. Result: %s. Gate: %s. Next: %s. '
                || 'Policy %s: %d RAM bytes, %d VRAM bytes. CPU quota: %s.',
                id, current_position, family, question, work_window, coalesce(outcome,'No result recorded'),
                decision_gate, next_decision,
                policy_revision, ram_bytes, vram_bytes, coalesce(cpu_quota,'none')) FROM study_plan;
        INSERT INTO historical_search
            SELECT c.id, 'Claim assessment',
                   c.id || ' [Claim] Imported verdict: ' || c.verdict || '. ' || c.assessment ||
                   ' Implication: ' || c.implication || ' Proposition assessed: ' || c.statement
            FROM claims c;
        INSERT INTO historical_search
            SELECT e.id, 'Relationship', printf('%s [%s; %s] %s %s %s. %s. %s',
                e.id, CASE WHEN r.origin LIKE 'source/%' THEN 'Drive snapshot' ELSE 'Local registry' END,
                e.epistemic, e.source, e.predicate, e.target, e.rationale, e.source_ids)
            FROM edges e JOIN records r ON r.id=e.id;
        INSERT INTO historical_search
            SELECT f.id, 'Finding',
                   f.id || ' [Finding] ' || f.as_of || ' ' || f.basis || ' — ' || f.statement ||
                   ' Scope: ' || f.limitation
            FROM findings f;
        INSERT INTO historical_search
            SELECT a.analysis_id, 'Analysis',
                   printf('%s [%s; %s/%s] %s vs %s (%s, n=%d %s, budget=%s): %s. delta=%s CI95=[%s,%s] p=%s family=%s',
                          a.analysis_id, a.study, a.canonical_status, a.disposition,
                          a.challenger_arm, a.control_arm, a.cohort_id, a.n_clusters, a.cluster_unit,
                          a.budget_id, a.estimand,
                          CASE WHEN a.point_delta IS NULL THEN 'n/a' ELSE printf('%.6g', a.point_delta) END,
                          CASE WHEN a.ci95_low IS NULL THEN 'n/a' ELSE printf('%.6g', a.ci95_low) END,
                          CASE WHEN a.ci95_high IS NULL THEN 'n/a' ELSE printf('%.6g', a.ci95_high) END,
                          CASE WHEN a.p_value IS NULL THEN 'n/a' ELSE printf('%.6g', a.p_value) END,
                          coalesce(a.multiplicity_family, 'none'))
            FROM analyses a;
        INSERT INTO historical_search
            SELECT edge_id, 'Lineage',
                   printf('%s [seq=%d %s %s] %s %s %s (%s): %s. Reopen: %s. Evidence: %s',
                          edge_id, seq_order, as_of, actor,
                          source_id, relation, target_id, target_disposition,
                          reason, coalesce(reopen_trigger, 'none'), coalesce(evidence_path, 'none'))
            FROM epistemic_lineage;
        INSERT INTO search(search) VALUES('integrity-check');
        INSERT INTO historical_search(historical_search) VALUES('integrity-check');
    """)
    check_integrity(db)
    check_search_membership(db)
    require(db.execute("SELECT count(*) FROM search WHERE body IS NULL OR trim(body)=''").fetchone()[0] == 0,
            "Search records must include text even when optional graph fields are empty")
    require(db.execute("SELECT count(*) FROM historical_search WHERE body IS NULL OR trim(body)=''").fetchone()[0] == 0,
            "Historical search records must include text even when optional graph fields are empty")
    db.commit()


def check_closure_parity(db):
    revoked = {r[0] for r in db.execute("SELECT id FROM revoked_records")}
    curated_derived = {r[0] for r in db.execute("SELECT record_id FROM curated_derived_records")}
    members = {}
    for gid, pid in db.execute("SELECT group_id, premise_id FROM support_group_members"):
        members.setdefault(gid, []).append(pid)
    by_rec = {}
    for gid, rid in db.execute("SELECT group_id, record_id FROM effective_support_groups"):
        by_rec.setdefault(rid, []).append(members.get(gid, []))
    edges = db.execute("SELECT id, source, target FROM edges").fetchall()
    expected = set(revoked)
    for rid in curated_derived:
        if rid not in by_rec:
            expected.add(rid)
    while True:
        changed = False
        for rid, rec_groups in by_rec.items():
            if rid not in expected and all(any(p in expected for p in grp) for grp in rec_groups):
                expected.add(rid)
                changed = True
        for eid, src, dst in edges:
            if eid not in expected and (src in expected or dst in expected):
                expected.add(eid)
                changed = True
        if not changed:
            break
    sql_collapsed = {r[0] for r in db.execute("SELECT id FROM collapsed_records")}
    require(sql_collapsed == expected,
            f"collapsed_records parity mismatch: sql_only={sorted(sql_collapsed - expected)[:5]} py_only={sorted(expected - sql_collapsed)[:5]}")


def check_integrity(db):
    require(db.execute("PRAGMA integrity_check").fetchall() == [("ok",)], "SQLite integrity failure")
    require(db.execute("PRAGMA foreign_key_check").fetchall() == [], "Foreign key failure")
    check_closure_parity(db)


def compare(existing, expected):
    check_integrity(existing)
    check_search_membership(existing)
    check_search_membership(expected)
    schema_sql = "SELECT type, name, sql FROM sqlite_schema ORDER BY type, name"
    require(existing.execute(schema_sql).fetchall() == expected.execute(schema_sql).fetchall(), "Database schema drift")
    tables = expected.execute("SELECT name FROM sqlite_schema WHERE type='table' ORDER BY name")
    for (table,) in tables:
        # Compare the FTS content through public tables. Shadow layouts vary by SQLite release.
        if table.startswith("search_") or table.startswith("historical_search_"):
            continue
        query = f'SELECT * FROM "{table}"'
        actual = set(existing.execute(query))
        wanted = set(expected.execute(query))
        require(actual == wanted and existing.execute(f'SELECT count(*) FROM "{table}"').fetchone()[0] == len(wanted),
                f"Database differs from inputs in {table}")
    for term in ("planning", "allocation", "supported", "benchmark", "supersedes", "not_promoted"):
        for tbl in ("search", "historical_search"):
            query = f"SELECT id FROM {tbl} WHERE {tbl} MATCH ? ORDER BY id"
            require(existing.execute(query, (term,)).fetchall() == expected.execute(query, (term,)).fetchall(),
                    f"{tbl} differs for {term}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="reconcile inputs and verify the existing index read-only")
    args = parser.parse_args()
    if args.check:
        expected = sqlite3.connect(":memory:")
        try:
            populate(expected)
            existing = sqlite3.connect(OUTPUT.as_uri() + "?mode=ro", uri=True)
            try:
                compare(existing, expected)
            finally:
                existing.close()
        finally:
            expected.close()
        print("Verified snapshot replicas, provenance, dependency graphs and the current SQLite index.")
    else:
        with TemporaryDirectory(dir=KB) as work:
            stage = Path(work) / OUTPUT.name
            db = sqlite3.connect(stage)
            try:
                populate(db)
            finally:
                db.close()
            os.replace(stage, OUTPUT)
        print(f"Built {OUTPUT.name} from reconciled local sources.")


if __name__ == "__main__":
    main()
