PRAGMA foreign_keys = ON;

CREATE TABLE files (
    path TEXT NOT NULL PRIMARY KEY CHECK (
        typeof(path) = 'text' AND path GLOB '*[!-~]*'
        AND NOT (path GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*')
        AND instr(path, char(0)) = 0
    ),
    bytes INTEGER NOT NULL,
    sha256 TEXT NOT NULL
);
CREATE TABLE records (
    id TEXT NOT NULL PRIMARY KEY CHECK (
        typeof(id) = 'text' AND id GLOB '*[!-~]*'
        AND NOT (id GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*')
        AND instr(id, char(0)) = 0
    ),
    kind TEXT NOT NULL CHECK (
        typeof(kind) = 'text' AND kind GLOB '*[!-~]*'
        AND NOT (kind GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*')
        AND instr(kind, char(0)) = 0
    ),
    origin TEXT NOT NULL CHECK (
        typeof(origin) = 'text' AND origin GLOB '*[!-~]*'
        AND NOT (origin GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*')
        AND instr(origin, char(0)) = 0
    ) REFERENCES files
);
CREATE TABLE nodes (
    id TEXT NOT NULL PRIMARY KEY REFERENCES records CHECK (
        typeof(id) = 'text' AND id GLOB '*[!-~]*'
        AND NOT (id GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*')
        AND instr(id, char(0)) = 0
    ),
    type TEXT, title TEXT, domain TEXT,
    epistemic TEXT, summary TEXT, source_ids TEXT, priority TEXT, status TEXT
);
CREATE TABLE edges (
    id TEXT NOT NULL PRIMARY KEY REFERENCES records CHECK (
        typeof(id) = 'text' AND id GLOB '*[!-~]*'
        AND NOT (id GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*')
        AND instr(id, char(0)) = 0
    ),
    source TEXT NOT NULL REFERENCES nodes CHECK (
        typeof(source) = 'text' AND source GLOB '*[!-~]*'
        AND NOT (source GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*')
        AND instr(source, char(0)) = 0
    ),
    predicate TEXT NOT NULL,
    target TEXT NOT NULL REFERENCES nodes CHECK (
        typeof(target) = 'text' AND target GLOB '*[!-~]*'
        AND NOT (target GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*')
        AND instr(target, char(0)) = 0
    ),
    rationale TEXT, source_ids TEXT, epistemic TEXT
);
CREATE INDEX outgoing ON edges(source, predicate);
CREATE INDEX incoming ON edges(target, predicate);
CREATE INDEX idx_edges_src ON edges(source);
CREATE INDEX idx_edges_tgt ON edges(target);
CREATE TABLE claims (
    id TEXT NOT NULL PRIMARY KEY CHECK (
        typeof(id) = 'text' AND id GLOB '*[!-~]*'
        AND NOT (id GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*')
        AND instr(id, char(0)) = 0
    ) REFERENCES nodes,
    statement TEXT, verdict TEXT NOT NULL,
    assessment TEXT NOT NULL, source_ids TEXT, implication TEXT
);
CREATE TABLE experiments (
    id TEXT NOT NULL PRIMARY KEY CHECK (
        typeof(id) = 'text' AND id GLOB '*[!-~]*'
        AND NOT (id GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*')
        AND instr(id, char(0)) = 0
    ) REFERENCES nodes,
    family TEXT, question TEXT, baseline TEXT,
    treatment TEXT, controls TEXT, metrics TEXT, decision_gate TEXT, falsifier TEXT,
    device TEXT, dependencies TEXT, priority TEXT, phase TEXT, status TEXT
);
CREATE TABLE roadmap (
    id TEXT NOT NULL PRIMARY KEY CHECK (
        typeof(id) = 'text' AND id GLOB '*[!-~]*'
        AND NOT (id GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*')
        AND instr(id, char(0)) = 0
    ) REFERENCES nodes,
    phase TEXT, workstream TEXT, deliverable TEXT,
    entry TEXT, exit_gate TEXT, dependencies TEXT, priority TEXT, status TEXT
);
CREATE TABLE hardware (
    id TEXT NOT NULL PRIMARY KEY CHECK (
        typeof(id) = 'text' AND id GLOB '*[!-~]*'
        AND NOT (id GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*')
        AND instr(id, char(0)) = 0
    ) REFERENCES nodes,
    item TEXT, assumption TEXT,
    design_requirement TEXT, verification TEXT, status TEXT, source_ids TEXT
);
CREATE TABLE decisions (
    id TEXT NOT NULL PRIMARY KEY CHECK (
        typeof(id) = 'text' AND id GLOB '*[!-~]*'
        AND NOT (id GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*')
        AND instr(id, char(0)) = 0
    ) REFERENCES nodes,
    topic TEXT, preferred TEXT, alternative TEXT,
    rationale TEXT, pivot_trigger TEXT, status TEXT
);
CREATE TABLE sources (
    id TEXT NOT NULL PRIMARY KEY CHECK (
        typeof(id) = 'text' AND id GLOB '*[!-~]*'
        AND NOT (id GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*')
        AND instr(id, char(0)) = 0
    ) REFERENCES nodes,
    title TEXT, url TEXT, kind TEXT,
    year INTEGER, scope TEXT, caveat TEXT
);
CREATE TABLE findings (
    id TEXT NOT NULL PRIMARY KEY REFERENCES records CHECK (
        typeof(id) = 'text' AND id GLOB '*[!-~]*'
        AND NOT (id GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*')
        AND instr(id, char(0)) = 0
    ),
    as_of TEXT NOT NULL, basis TEXT NOT NULL,
    statement TEXT NOT NULL, limitation TEXT NOT NULL
);
CREATE TABLE decision_ledger (
    id TEXT NOT NULL PRIMARY KEY CHECK (
        typeof(id) = 'text' AND id GLOB '*[!-~]*'
        AND NOT (id GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*')
        AND instr(id, char(0)) = 0
    ) REFERENCES decisions,
    as_of TEXT NOT NULL,
    supersedes TEXT UNIQUE REFERENCES decisions CHECK (
        supersedes IS NULL OR (
            typeof(supersedes) = 'text' AND supersedes GLOB '*[!-~]*'
            AND NOT (supersedes GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*')
            AND instr(supersedes, char(0)) = 0
        )
    )
);
CREATE TABLE decision_findings (
    decision_id TEXT NOT NULL CHECK (
        typeof(decision_id) = 'text' AND decision_id GLOB '*[!-~]*'
        AND NOT (decision_id GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*')
        AND instr(decision_id, char(0)) = 0
    ) REFERENCES decision_ledger,
    finding_id TEXT NOT NULL CHECK (
        typeof(finding_id) = 'text' AND finding_id GLOB '*[!-~]*'
        AND NOT (finding_id GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*')
        AND instr(finding_id, char(0)) = 0
    ) REFERENCES findings,
    PRIMARY KEY(decision_id, finding_id)
);
CREATE VIEW current_decisions AS
    SELECT d.*, l.as_of, l.supersedes
    FROM decision_ledger l JOIN decisions d ON d.id = l.id
    WHERE NOT EXISTS (SELECT 1 FROM decision_ledger newer WHERE newer.supersedes = l.id)
      AND d.id NOT IN (SELECT id FROM collapsed_records);
CREATE TABLE citations (
    record_id TEXT NOT NULL CHECK (
        typeof(record_id) = 'text' AND record_id GLOB '*[!-~]*'
        AND NOT (record_id GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*')
        AND instr(record_id, char(0)) = 0
    ) REFERENCES records,
    source_id TEXT NOT NULL CHECK (
        typeof(source_id) = 'text' AND source_id GLOB '*[!-~]*'
        AND NOT (source_id GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*')
        AND instr(source_id, char(0)) = 0
    ) REFERENCES sources,
    PRIMARY KEY(record_id, source_id)
);
CREATE TABLE finding_subjects (
    finding_id TEXT NOT NULL CHECK (
        typeof(finding_id) = 'text' AND finding_id GLOB '*[!-~]*'
        AND NOT (finding_id GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*')
        AND instr(finding_id, char(0)) = 0
    ) REFERENCES findings,
    subject_id TEXT NOT NULL CHECK (
        typeof(subject_id) = 'text' AND subject_id GLOB '*[!-~]*'
        AND NOT (subject_id GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*')
        AND instr(subject_id, char(0)) = 0
    ) REFERENCES nodes,
    PRIMARY KEY(finding_id, subject_id)
);
CREATE TABLE resource_policy (
    revision TEXT NOT NULL PRIMARY KEY CHECK (
        typeof(revision) = 'text' AND revision GLOB '*[!-~]*'
        AND NOT (revision GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*')
        AND instr(revision, char(0)) = 0
    ),
    effective_date TEXT NOT NULL, ram_bytes INTEGER NOT NULL,
    vram_bytes INTEGER NOT NULL, swap_bytes INTEGER NOT NULL, cpu_quota TEXT,
    max_workers INTEGER NOT NULL, gpu_qualification TEXT NOT NULL
);
CREATE TABLE queue (
    position INTEGER NOT NULL PRIMARY KEY,
    study TEXT UNIQUE NOT NULL CHECK (
        typeof(study) = 'text' AND study GLOB '*[!-~]*'
        AND NOT (study GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*')
        AND instr(study, char(0)) = 0
    ) REFERENCES experiments,
    work_window TEXT NOT NULL, current_position TEXT NOT NULL, next_decision TEXT NOT NULL,
    owner TEXT NOT NULL, model TEXT NOT NULL, acceptance TEXT NOT NULL,
    question TEXT, baseline TEXT, metrics TEXT, falsifier TEXT, device TEXT, outcome TEXT,
    policy_revision TEXT NOT NULL DEFAULT 'fedora-shared-v3' REFERENCES resource_policy(revision)
);
CREATE TABLE study_evidence (
    study TEXT NOT NULL CHECK (
        typeof(study) = 'text' AND study GLOB '*[!-~]*'
        AND NOT (study GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*')
        AND instr(study, char(0)) = 0
    ) REFERENCES queue(study),
    path TEXT NOT NULL CHECK (
        typeof(path) = 'text' AND path GLOB '*[!-~]*'
        AND NOT (path GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*')
        AND instr(path, char(0)) = 0
    ) REFERENCES files(path),
    PRIMARY KEY(study, path)
);
CREATE TABLE documents (
    path TEXT NOT NULL PRIMARY KEY CHECK (
        typeof(path) = 'text' AND path GLOB '*[!-~]*'
        AND NOT (path GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*')
        AND instr(path, char(0)) = 0
    ) REFERENCES files,
    content TEXT NOT NULL
);
CREATE TABLE metadata (
    key TEXT NOT NULL PRIMARY KEY CHECK (
        typeof(key) = 'text' AND key GLOB '*[!-~]*'
        AND NOT (key GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*')
        AND instr(key, char(0)) = 0
    ),
    value TEXT NOT NULL
);
CREATE VIRTUAL TABLE search USING fts5(id UNINDEXED, kind UNINDEXED, body);
CREATE VIRTUAL TABLE historical_search USING fts5(id UNINDEXED, kind UNINDEXED, body);

-- Epoch 2 STRICT tables (SQLite 3.51.2)
CREATE TABLE attempts (
    attempt_id TEXT NOT NULL PRIMARY KEY CHECK (
        attempt_id GLOB '*[!-~]*'
        AND NOT (attempt_id GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*')
        AND instr(attempt_id, char(0)) = 0
    ),
    study TEXT NOT NULL REFERENCES experiments(id) CHECK (
        study GLOB '*[!-~]*' AND NOT (study GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*') AND instr(study, char(0)) = 0
    ),
    host_profile TEXT NOT NULL CHECK (
        host_profile GLOB '*[!-~]*' AND NOT (host_profile GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*') AND instr(host_profile, char(0)) = 0
    ),
    policy_revision TEXT NOT NULL REFERENCES resource_policy(revision) CHECK (
        policy_revision GLOB '*[!-~]*' AND NOT (policy_revision GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*') AND instr(policy_revision, char(0)) = 0
    ),
    git_sha TEXT NOT NULL CHECK (
        git_sha GLOB '*[!-~]*' AND NOT (git_sha GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*') AND instr(git_sha, char(0)) = 0
    ),
    input_sha256 TEXT NOT NULL CHECK (
        input_sha256 GLOB '*[!-~]*' AND NOT (input_sha256 GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*') AND instr(input_sha256, char(0)) = 0
    ),
    evaluator_sha256 TEXT NOT NULL CHECK (
        evaluator_sha256 GLOB '*[!-~]*' AND NOT (evaluator_sha256 GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*') AND instr(evaluator_sha256, char(0)) = 0
    ),
    terminal_status TEXT NOT NULL CHECK (
        terminal_status GLOB '*[!-~]*'
        AND NOT (terminal_status GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*')
        AND instr(terminal_status, char(0)) = 0
    ),
    receipt_path TEXT NOT NULL CHECK (
        receipt_path GLOB '*[!-~]*' AND NOT (receipt_path GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*') AND instr(receipt_path, char(0)) = 0
    ),
    fabric_row TEXT CHECK (
        fabric_row IS NULL OR (fabric_row GLOB '*[!-~]*' AND NOT (fabric_row GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*') AND instr(fabric_row, char(0)) = 0)
    )
) STRICT;
CREATE INDEX idx_attempts_study ON attempts(study);

CREATE TABLE metric_cells (
    attempt_id TEXT NOT NULL REFERENCES attempts(attempt_id) CHECK (
        attempt_id GLOB '*[!-~]*' AND NOT (attempt_id GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*') AND instr(attempt_id, char(0)) = 0
    ),
    arm_id TEXT NOT NULL CHECK (
        arm_id GLOB '*[!-~]*' AND NOT (arm_id GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*') AND instr(arm_id, char(0)) = 0
    ),
    fit_id TEXT NOT NULL CHECK (
        fit_id GLOB '*[!-~]*' AND NOT (fit_id GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*') AND instr(fit_id, char(0)) = 0
    ),
    cohort_id TEXT NOT NULL CHECK (
        cohort_id GLOB '*[!-~]*' AND NOT (cohort_id GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*') AND instr(cohort_id, char(0)) = 0
    ),
    stratum_id TEXT NOT NULL CHECK (
        stratum_id GLOB '*[!-~]*' AND NOT (stratum_id GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*') AND instr(stratum_id, char(0)) = 0
    ),
    budget_id TEXT NOT NULL CHECK (
        budget_id GLOB '*[!-~]*' AND NOT (budget_id GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*') AND instr(budget_id, char(0)) = 0
    ),
    metric_id TEXT NOT NULL CHECK (
        metric_id GLOB '*[!-~]*' AND NOT (metric_id GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*') AND instr(metric_id, char(0)) = 0
    ),
    value REAL NOT NULL,
    denominator INTEGER CHECK (denominator IS NULL OR denominator >= 0),
    PRIMARY KEY (attempt_id, arm_id, fit_id, cohort_id, stratum_id, budget_id, metric_id)
) STRICT, WITHOUT ROWID;

CREATE TABLE analyses (
    analysis_id TEXT NOT NULL PRIMARY KEY CHECK (
        analysis_id GLOB '*[!-~]*'
        AND NOT (analysis_id GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*')
        AND instr(analysis_id, char(0)) = 0
    ),
    study TEXT NOT NULL REFERENCES experiments(id) CHECK (
        study GLOB '*[!-~]*' AND NOT (study GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*') AND instr(study, char(0)) = 0
    ),
    challenger_arm TEXT NOT NULL CHECK (
        challenger_arm GLOB '*[!-~]*' AND NOT (challenger_arm GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*') AND instr(challenger_arm, char(0)) = 0
    ),
    control_arm TEXT NOT NULL CHECK (
        control_arm GLOB '*[!-~]*' AND NOT (control_arm GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*') AND instr(control_arm, char(0)) = 0
    ),
    cohort_id TEXT NOT NULL CHECK (
        cohort_id GLOB '*[!-~]*' AND NOT (cohort_id GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*') AND instr(cohort_id, char(0)) = 0
    ),
    cluster_unit TEXT NOT NULL CHECK (
        cluster_unit GLOB '*[!-~]*' AND NOT (cluster_unit GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*') AND instr(cluster_unit, char(0)) = 0
    ),
    n_clusters INTEGER NOT NULL CHECK (n_clusters >= 0),
    budget_id TEXT NOT NULL CHECK (
        budget_id GLOB '*[!-~]*' AND NOT (budget_id GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*') AND instr(budget_id, char(0)) = 0
    ),
    estimand TEXT NOT NULL,
    point_delta REAL,
    ci95_low REAL,
    ci95_high REAL,
    p_value REAL,
    multiplicity_family TEXT CHECK (
        multiplicity_family IS NULL OR (multiplicity_family GLOB '*[!-~]*' AND NOT (multiplicity_family GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*') AND instr(multiplicity_family, char(0)) = 0)
    ),
    canonical_status TEXT NOT NULL CHECK (canonical_status IN (
        'proved', 'bounded', 'tested', 'refuted', 'unknown', 'stale'
    )),
    disposition TEXT NOT NULL CHECK (disposition IN (
        'active', 'promoted', 'not_promoted', 'superseded',
        'falsified', 'invalidated_methodology', 'scoped_only', 'hardware_blocked'
    ))
) STRICT;
CREATE INDEX idx_analyses_study ON analyses(study);

CREATE TABLE epistemic_lineage (
    edge_id TEXT NOT NULL PRIMARY KEY CHECK (
        edge_id GLOB '*[!-~]*'
        AND NOT (edge_id GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*')
        AND instr(edge_id, char(0)) = 0
    ),
    seq_order INTEGER NOT NULL UNIQUE,
    as_of TEXT NOT NULL CHECK (
        as_of GLOB '*[!-~]*' AND NOT (as_of GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*') AND instr(as_of, char(0)) = 0
    ),
    actor TEXT NOT NULL CHECK (
        actor GLOB '*[!-~]*' AND NOT (actor GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*') AND instr(actor, char(0)) = 0
    ),
    source_id TEXT NOT NULL CHECK (
        source_id GLOB '*[!-~]*'
        AND NOT (source_id GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*')
        AND instr(source_id, char(0)) = 0
    ),
    source_kind TEXT NOT NULL CHECK (
        source_kind GLOB '*[!-~]*' AND NOT (source_kind GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*') AND instr(source_kind, char(0)) = 0
    ),
    relation TEXT NOT NULL CHECK (relation IN (
        'supersedes', 'invalidates', 'falsifies', 'refines', 'contradicts', 'waives_prerequisite'
    )),
    target_id TEXT NOT NULL CHECK (
        target_id GLOB '*[!-~]*'
        AND NOT (target_id GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*')
        AND instr(target_id, char(0)) = 0
    ),
    target_kind TEXT NOT NULL CHECK (
        target_kind GLOB '*[!-~]*' AND NOT (target_kind GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*') AND instr(target_kind, char(0)) = 0
    ),
    target_disposition TEXT NOT NULL CHECK (target_disposition IN (
        'superseded', 'falsified', 'invalidated_methodology', 'scoped_only', 'retracted', 'waived'
    )),
    reason TEXT NOT NULL,
    reopen_trigger TEXT,
    evidence_path TEXT CHECK (
        evidence_path IS NULL OR (evidence_path GLOB '*[!-~]*' AND NOT (evidence_path GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*') AND instr(evidence_path, char(0)) = 0)
    )
) STRICT;
CREATE INDEX idx_lineage_target ON epistemic_lineage(target_id);
CREATE INDEX idx_lineage_source ON epistemic_lineage(source_id);

CREATE TABLE support_groups (
    group_id TEXT NOT NULL PRIMARY KEY CHECK (
        group_id GLOB '*[!-~]*'
        AND NOT (group_id GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*')
        AND instr(group_id, char(0)) = 0
    ),
    record_id TEXT NOT NULL REFERENCES records(id) CHECK (
        record_id GLOB '*[!-~]*'
        AND NOT (record_id GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*')
        AND instr(record_id, char(0)) = 0
    ),
    rationale TEXT NOT NULL
) STRICT, WITHOUT ROWID;
CREATE INDEX idx_support_groups_record ON support_groups(record_id);

CREATE TABLE support_group_members (
    group_id TEXT NOT NULL REFERENCES support_groups(group_id) CHECK (
        group_id GLOB '*[!-~]*'
        AND NOT (group_id GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*')
        AND instr(group_id, char(0)) = 0
    ),
    premise_id TEXT NOT NULL REFERENCES records(id) CHECK (
        premise_id GLOB '*[!-~]*'
        AND NOT (premise_id GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*')
        AND instr(premise_id, char(0)) = 0
    ),
    PRIMARY KEY (group_id, premise_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX idx_support_members_premise ON support_group_members(premise_id);

CREATE TABLE storage_bundles (
    bundle_id TEXT NOT NULL PRIMARY KEY CHECK (
        bundle_id GLOB '*[!-~]*'
        AND NOT (bundle_id GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*')
        AND instr(bundle_id, char(0)) = 0
    ),
    logical_path TEXT NOT NULL CHECK (
        logical_path GLOB '*[!-~]*' AND NOT (logical_path GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*') AND instr(logical_path, char(0)) = 0
    ),
    tier TEXT NOT NULL CHECK (
        tier GLOB '*[!-~]*' AND NOT (tier GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*') AND instr(tier, char(0)) = 0
    ),
    custody_class TEXT NOT NULL CHECK (
        custody_class GLOB '*[!-~]*' AND NOT (custody_class GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*') AND instr(custody_class, char(0)) = 0
    ),
    exclusive_bytes INTEGER NOT NULL CHECK (exclusive_bytes >= 0),
    shared_hardlink_bytes INTEGER NOT NULL CHECK (shared_hardlink_bytes >= 0),
    bundle_sha256 TEXT CHECK (
        bundle_sha256 IS NULL OR (bundle_sha256 GLOB '*[!-~]*' AND NOT (bundle_sha256 GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*') AND instr(bundle_sha256, char(0)) = 0)
    ),
    manifest_sha256 TEXT CHECK (
        manifest_sha256 IS NULL OR (manifest_sha256 GLOB '*[!-~]*' AND NOT (manifest_sha256 GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*') AND instr(manifest_sha256, char(0)) = 0)
    ),
    remote_uri TEXT CHECK (
        remote_uri IS NULL OR (remote_uri GLOB '*[!-~]*' AND NOT (remote_uri GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*') AND instr(remote_uri, char(0)) = 0)
    ),
    remote_object_id TEXT CHECK (
        remote_object_id IS NULL OR (remote_object_id GLOB '*[!-~]*' AND NOT (remote_object_id GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*') AND instr(remote_object_id, char(0)) = 0)
    ),
    restore_verified_at TEXT CHECK (
        restore_verified_at IS NULL OR (restore_verified_at GLOB '*[!-~]*' AND NOT (restore_verified_at GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*') AND instr(restore_verified_at, char(0)) = 0)
    ),
    evicted_at TEXT CHECK (
        evicted_at IS NULL OR (evicted_at GLOB '*[!-~]*' AND NOT (evicted_at GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*') AND instr(evicted_at, char(0)) = 0)
    ),
    status TEXT NOT NULL CHECK (
        status GLOB '*[!-~]*' AND NOT (status GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*') AND instr(status, char(0)) = 0
    )
) STRICT;
CREATE INDEX idx_storage_bundles_status ON storage_bundles(status);

CREATE TABLE curated_derived_records (
    record_id TEXT NOT NULL PRIMARY KEY REFERENCES records(id) CHECK (
        record_id GLOB '*[!-~]*'
        AND NOT (record_id GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*')
        AND instr(record_id, char(0)) = 0
    ),
    shard_origin TEXT NOT NULL CHECK (
        shard_origin GLOB '*[!-~]*' AND NOT (shard_origin GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*') AND instr(shard_origin, char(0)) = 0
    )
) STRICT, WITHOUT ROWID;

CREATE TABLE superseded_support_groups (
    group_id TEXT NOT NULL PRIMARY KEY REFERENCES support_groups(group_id) CHECK (
        group_id GLOB '*[!-~]*'
        AND NOT (group_id GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*')
        AND instr(group_id, char(0)) = 0
    ),
    replacement_group_id TEXT REFERENCES support_groups(group_id) CHECK (
        replacement_group_id IS NULL OR (
            replacement_group_id != group_id
            AND replacement_group_id GLOB '*[!-~]*'
            AND NOT (replacement_group_id GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*')
            AND instr(replacement_group_id, char(0)) = 0
        )
    ),
    reason TEXT NOT NULL,
    shard_origin TEXT NOT NULL CHECK (
        shard_origin GLOB '*[!-~]*' AND NOT (shard_origin GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*') AND instr(shard_origin, char(0)) = 0
    )
) STRICT, WITHOUT ROWID;

CREATE TABLE record_overlays (
    record_id TEXT NOT NULL PRIMARY KEY REFERENCES records(id) CHECK (
        record_id GLOB '*[!-~]*'
        AND NOT (record_id GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*')
        AND instr(record_id, char(0)) = 0
    ),
    scoped_note TEXT NOT NULL,
    effective_summary TEXT,
    effective_control_arm TEXT CHECK (
        effective_control_arm IS NULL OR (effective_control_arm GLOB '*[!-~]*' AND NOT (effective_control_arm GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*') AND instr(effective_control_arm, char(0)) = 0)
    ),
    effective_estimand TEXT,
    effective_canonical_status TEXT CHECK (
        effective_canonical_status IS NULL OR effective_canonical_status IN (
            'proved', 'bounded', 'tested', 'refuted', 'unknown', 'stale'
        )
    ),
    clear_point_delta INTEGER NOT NULL DEFAULT 0 CHECK (clear_point_delta IN (0, 1)),
    effective_point_delta REAL,
    clear_ci95_low INTEGER NOT NULL DEFAULT 0 CHECK (clear_ci95_low IN (0, 1)),
    effective_ci95_low REAL,
    clear_ci95_high INTEGER NOT NULL DEFAULT 0 CHECK (clear_ci95_high IN (0, 1)),
    effective_ci95_high REAL,
    as_of TEXT NOT NULL CHECK (
        as_of GLOB '*[!-~]*' AND NOT (as_of GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*') AND instr(as_of, char(0)) = 0
    ),
    shard_origin TEXT NOT NULL CHECK (
        shard_origin GLOB '*[!-~]*' AND NOT (shard_origin GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*') AND instr(shard_origin, char(0)) = 0
    )
) STRICT, WITHOUT ROWID;

CREATE VIEW effective_support_groups AS
    SELECT group_id, record_id, rationale
    FROM support_groups
    WHERE group_id NOT IN (SELECT group_id FROM superseded_support_groups);

CREATE VIEW effective_analyses AS
    SELECT a.analysis_id,
           a.study,
           a.challenger_arm,
           coalesce(ro.effective_control_arm, a.control_arm) AS control_arm,
           a.cohort_id,
           a.cluster_unit,
           a.n_clusters,
           a.budget_id,
           coalesce(ro.effective_estimand, a.estimand) AS estimand,
           CASE WHEN coalesce(ro.clear_point_delta, 0) != 0 THEN ro.effective_point_delta
                ELSE coalesce(ro.effective_point_delta, a.point_delta) END AS point_delta,
           CASE WHEN coalesce(ro.clear_ci95_low, 0) != 0 THEN ro.effective_ci95_low
                ELSE coalesce(ro.effective_ci95_low, a.ci95_low) END AS ci95_low,
           CASE WHEN coalesce(ro.clear_ci95_high, 0) != 0 THEN ro.effective_ci95_high
                ELSE coalesce(ro.effective_ci95_high, a.ci95_high) END AS ci95_high,
           a.p_value,
           a.multiplicity_family,
           coalesce(ro.effective_canonical_status, a.canonical_status) AS canonical_status,
           a.disposition,
           ro.scoped_note,
           ro.as_of AS overlay_as_of
    FROM analyses a
    LEFT JOIN record_overlays ro ON ro.record_id = a.analysis_id;

CREATE VIEW effective_nodes AS
    SELECT n.id,
           n.type,
           n.title,
           n.domain,
           n.epistemic,
           coalesce(ro.effective_summary, n.summary) AS summary,
           n.source_ids,
           n.priority,
           n.status,
           ro.scoped_note,
           ro.as_of AS overlay_as_of
    FROM nodes n
    LEFT JOIN record_overlays ro ON ro.record_id = n.id;

CREATE VIEW dep_edge AS
    SELECT m.premise_id AS src, g.record_id AS dst
    FROM effective_support_groups g
    JOIN support_group_members m ON m.group_id = g.group_id
    UNION ALL
    SELECT source AS src, id AS dst FROM edges
    UNION ALL
    SELECT target AS src, id AS dst FROM edges;

CREATE TRIGGER trg_sgm_no_cycle_ins BEFORE INSERT ON support_group_members
WHEN EXISTS (
    SELECT 1 FROM effective_support_groups g
    WHERE g.group_id = NEW.group_id
      AND (
          g.record_id = NEW.premise_id
          OR EXISTS (
              WITH RECURSIVE r(x) AS (
                  SELECT dst FROM dep_edge WHERE src = g.record_id
                  UNION
                  SELECT d.dst FROM r JOIN dep_edge d ON d.src = r.x
              )
              SELECT 1 FROM r WHERE x = NEW.premise_id
          )
      )
)
BEGIN
    SELECT RAISE(ABORT, 'Dependency cycle rejected in support_group_members');
END;

CREATE TRIGGER trg_sgm_no_cycle_upd BEFORE UPDATE ON support_group_members
WHEN EXISTS (
    SELECT 1 FROM effective_support_groups g
    WHERE g.group_id = NEW.group_id
      AND (
          g.record_id = NEW.premise_id
          OR EXISTS (
              WITH RECURSIVE r(x) AS (
                  SELECT dst FROM dep_edge WHERE src = g.record_id
                  UNION
                  SELECT d.dst FROM r JOIN dep_edge d ON d.src = r.x
              )
              SELECT 1 FROM r WHERE x = NEW.premise_id
          )
      )
)
BEGIN
    SELECT RAISE(ABORT, 'Dependency cycle rejected on support_group_members update');
END;

CREATE TRIGGER trg_sg_no_cycle_ins BEFORE INSERT ON support_groups
WHEN NEW.group_id NOT IN (SELECT group_id FROM superseded_support_groups)
 AND EXISTS (
    SELECT 1 FROM support_group_members m
    WHERE m.group_id = NEW.group_id
      AND (
          m.premise_id = NEW.record_id
          OR EXISTS (
              WITH RECURSIVE r(x) AS (
                  SELECT dst FROM dep_edge WHERE src = NEW.record_id
                  UNION
                  SELECT d.dst FROM r JOIN dep_edge d ON d.src = r.x
              )
              SELECT 1 FROM r WHERE x = m.premise_id
          )
      )
)
BEGIN
    SELECT RAISE(ABORT, 'Dependency cycle rejected on support_groups insert');
END;

CREATE TRIGGER trg_sg_no_cycle_upd BEFORE UPDATE ON support_groups
WHEN NEW.group_id NOT IN (SELECT group_id FROM superseded_support_groups)
 AND EXISTS (
    SELECT 1 FROM support_group_members m
    WHERE m.group_id = NEW.group_id
      AND (
          m.premise_id = NEW.record_id
          OR EXISTS (
              WITH RECURSIVE r(x) AS (
                  SELECT dst FROM dep_edge WHERE src = NEW.record_id
                  UNION
                  SELECT d.dst FROM r JOIN dep_edge d ON d.src = r.x
              )
              SELECT 1 FROM r WHERE x = m.premise_id
          )
      )
)
BEGIN
    SELECT RAISE(ABORT, 'Dependency cycle rejected on support_groups update');
END;

CREATE TRIGGER trg_sup_sg_no_cycle_del BEFORE DELETE ON superseded_support_groups
WHEN EXISTS (
    SELECT 1 FROM support_groups g
    JOIN support_group_members m ON m.group_id = g.group_id
    WHERE g.group_id = OLD.group_id
      AND (
          m.premise_id = g.record_id
          OR EXISTS (
              WITH RECURSIVE r(x) AS (
                  SELECT dst FROM dep_edge WHERE src = g.record_id
                  UNION
                  SELECT d.dst FROM r JOIN dep_edge d ON d.src = r.x
              )
              SELECT 1 FROM r WHERE x = m.premise_id
          )
      )
)
BEGIN
    SELECT RAISE(ABORT, 'Dependency cycle rejected when restoring superseded support group');
END;

CREATE TRIGGER trg_sup_sg_no_cycle_upd BEFORE UPDATE ON superseded_support_groups
WHEN NEW.group_id != OLD.group_id
 AND EXISTS (
    SELECT 1 FROM support_groups g
    JOIN support_group_members m ON m.group_id = g.group_id
    WHERE g.group_id = OLD.group_id
      AND (
          m.premise_id = g.record_id
          OR EXISTS (
              WITH RECURSIVE r(x) AS (
                  SELECT dst FROM dep_edge WHERE src = g.record_id
                  UNION
                  SELECT d.dst FROM r JOIN dep_edge d ON d.src = r.x
              )
              SELECT 1 FROM r WHERE x = m.premise_id
          )
      )
)
BEGIN
    SELECT RAISE(ABORT, 'Dependency cycle rejected on superseded_support_groups update');
END;

CREATE TRIGGER trg_sup_sg_no_cycle_after_ins AFTER INSERT ON superseded_support_groups
WHEN EXISTS (
    SELECT 1 FROM effective_support_groups g
    JOIN support_group_members m ON m.group_id = g.group_id
    WHERE m.premise_id = g.record_id
       OR EXISTS (
           WITH RECURSIVE r(x) AS (
               SELECT dst FROM dep_edge WHERE src = g.record_id
               UNION
               SELECT d.dst FROM r JOIN dep_edge d ON d.src = r.x
           )
           SELECT 1 FROM r WHERE x = m.premise_id
       )
)
BEGIN
    SELECT RAISE(ABORT, 'Dependency cycle rejected after superseded_support_groups insert');
END;

CREATE TRIGGER trg_edges_no_cycle_ins BEFORE INSERT ON edges
WHEN NEW.id = NEW.source
  OR NEW.id = NEW.target
  OR EXISTS (
      WITH RECURSIVE r(x) AS (
          SELECT dst FROM dep_edge WHERE src = NEW.id
          UNION
          SELECT d.dst FROM r JOIN dep_edge d ON d.src = r.x
      )
      SELECT 1 FROM r WHERE x IN (NEW.source, NEW.target)
  )
BEGIN
    SELECT RAISE(ABORT, 'Dependency cycle rejected in edges');
END;

CREATE TRIGGER trg_edges_no_cycle_upd BEFORE UPDATE ON edges
WHEN NEW.id = NEW.source
  OR NEW.id = NEW.target
  OR EXISTS (
      WITH RECURSIVE r(x) AS (
          SELECT dst FROM dep_edge WHERE src = NEW.id
          UNION
          SELECT d.dst FROM r JOIN dep_edge d ON d.src = r.x
      )
      SELECT 1 FROM r WHERE x IN (NEW.source, NEW.target)
  )
BEGIN
    SELECT RAISE(ABORT, 'Dependency cycle rejected on edges update');
END;

CREATE TRIGGER trg_lineage_no_cycle_ins BEFORE INSERT ON epistemic_lineage
WHEN NEW.relation IN ('supersedes', 'invalidates', 'falsifies')
 AND (
     NEW.source_id = NEW.target_id
     OR EXISTS (
         WITH RECURSIVE anc(id) AS (
             SELECT target_id FROM epistemic_lineage
             WHERE source_id = NEW.target_id AND relation IN ('supersedes', 'invalidates', 'falsifies')
             UNION
             SELECT el.target_id FROM anc JOIN epistemic_lineage el
             ON el.source_id = anc.id AND el.relation IN ('supersedes', 'invalidates', 'falsifies')
         )
         SELECT 1 FROM anc WHERE id = NEW.source_id
     )
 )
BEGIN
    SELECT RAISE(ABORT, 'Epistemic lineage cycle rejected');
END;

CREATE TRIGGER trg_lineage_no_cycle_upd BEFORE UPDATE ON epistemic_lineage
WHEN NEW.relation IN ('supersedes', 'invalidates', 'falsifies')
 AND (
     NEW.source_id = NEW.target_id
     OR EXISTS (
         WITH RECURSIVE anc(id) AS (
             SELECT target_id FROM epistemic_lineage
             WHERE edge_id != NEW.edge_id AND source_id = NEW.target_id AND relation IN ('supersedes', 'invalidates', 'falsifies')
             UNION
             SELECT el.target_id FROM anc JOIN epistemic_lineage el
             ON el.edge_id != NEW.edge_id AND el.source_id = anc.id AND el.relation IN ('supersedes', 'invalidates', 'falsifies')
         )
         SELECT 1 FROM anc WHERE id = NEW.source_id
     )
 )
BEGIN
    SELECT RAISE(ABORT, 'Epistemic lineage cycle rejected on update');
END;

-- Epoch 1 views (study_plan fixed to join on q.policy_revision)
CREATE VIEW prerequisites AS
    SELECT e.source AS study, e.target AS prerequisite, e.id AS edge
    FROM edges e JOIN experiments x ON x.id = e.source
    WHERE e.predicate = 'requires';
CREATE VIEW prerequisite_closure AS
    WITH RECURSIVE links(study, prerequisite) AS (
        SELECT study, prerequisite FROM prerequisites
        UNION
        SELECT links.study, p.prerequisite
        FROM links JOIN prerequisites p ON p.study = links.prerequisite
    ) SELECT study, prerequisite FROM links;
CREATE VIEW claim_register AS
    SELECT id, verdict AS imported_verdict, assessment, implication,
           source_ids, statement AS proposition_assessed
    FROM claims;
CREATE VIEW study_plan AS
    SELECT q.position, x.id, coalesce(q.question,x.question) AS question,
           q.work_window, q.current_position, x.dependencies, q.outcome, q.next_decision,
           coalesce(q.baseline,x.baseline) AS baseline, coalesce(q.metrics,x.metrics) AS metrics,
           q.acceptance AS decision_gate, coalesce(q.falsifier,x.falsifier) AS falsifier,
           coalesce(q.device,x.device) AS device, q.owner, q.model, p.revision AS policy_revision, p.ram_bytes, p.vram_bytes,
           p.swap_bytes, p.cpu_quota, p.max_workers, p.gpu_qualification,
           r.origin AS card_origin, 'workflow/ledger.json' AS queue_origin, x.family
    FROM queue q JOIN experiments x ON x.id=q.study JOIN records r ON r.id=x.id
    JOIN resource_policy p ON p.revision = q.policy_revision;

-- Epoch 2 epistemic withdrawal & lifecycle views
CREATE VIEW revoked_records AS
    SELECT DISTINCT target_id AS id FROM epistemic_lineage
    WHERE relation IN ('supersedes', 'invalidates', 'falsifies')
       OR target_disposition IN ('superseded', 'falsified', 'invalidated_methodology', 'retracted')
    UNION
    SELECT DISTINCT supersedes AS id FROM decision_ledger WHERE supersedes IS NOT NULL
    UNION
    SELECT DISTINCT analysis_id AS id FROM analyses
    WHERE disposition IN ('superseded', 'falsified', 'invalidated_methodology');

-- Implements NOT L(v) where L(v) = (v not in R) AND (FORALL e in E(v): L(e)) AND (EXISTS H in H_eff(v): FORALL p in H: L(p))
-- via exact O(V + E) unbounded worklist-BFS Knaster-Tarski fixed point over arbitrary DAG depth.
CREATE VIEW collapsed_records AS
    WITH RECURSIVE
      init_col(id) AS (
          SELECT id FROM revoked_records
          UNION
          SELECT cdr.record_id FROM curated_derived_records cdr
          WHERE NOT EXISTS (SELECT 1 FROM effective_support_groups g WHERE g.record_id = cdr.record_id)
      ),
      bfs(cset, work) AS (
          SELECT
              char(10) || coalesce((SELECT group_concat(id, char(10)) FROM init_col), '') || char(10),
              coalesce((SELECT group_concat(id || char(10), '') FROM init_col), '')
          UNION ALL
          SELECT
              bfs.cset || coalesce((
                  SELECT group_concat(u.dst || char(10), '')
                  FROM (
                      SELECT DISTINCT g.record_id AS dst
                      FROM support_group_members m
                      JOIN effective_support_groups g ON g.group_id = m.group_id
                      WHERE m.premise_id = substr(bfs.work, 1, instr(bfs.work, char(10)) - 1)
                      UNION
                      SELECT id AS dst FROM edges WHERE source = substr(bfs.work, 1, instr(bfs.work, char(10)) - 1)
                      UNION
                      SELECT id AS dst FROM edges WHERE target = substr(bfs.work, 1, instr(bfs.work, char(10)) - 1)
                  ) u
                  WHERE instr(bfs.cset, char(10) || u.dst || char(10)) = 0
                    AND (
                        EXISTS (
                            SELECT 1 FROM edges ed
                            WHERE ed.id = u.dst
                              AND (instr(bfs.cset, char(10) || ed.source || char(10)) > 0
                                   OR instr(bfs.cset, char(10) || ed.target || char(10)) > 0)
                        )
                        OR (EXISTS (SELECT 1 FROM effective_support_groups g WHERE g.record_id = u.dst)
                            AND NOT EXISTS (
                                SELECT 1 FROM effective_support_groups g2
                                WHERE g2.record_id = u.dst
                                  AND NOT EXISTS (
                                      SELECT 1 FROM support_group_members m2
                                      WHERE m2.group_id = g2.group_id
                                        AND instr(bfs.cset, char(10) || m2.premise_id || char(10)) > 0
                                  )
                            ))
                    )
              ), ''),
              substr(bfs.work, instr(bfs.work, char(10)) + 1) || coalesce((
                  SELECT group_concat(u.dst || char(10), '')
                  FROM (
                      SELECT DISTINCT g.record_id AS dst
                      FROM support_group_members m
                      JOIN effective_support_groups g ON g.group_id = m.group_id
                      WHERE m.premise_id = substr(bfs.work, 1, instr(bfs.work, char(10)) - 1)
                      UNION
                      SELECT id AS dst FROM edges WHERE source = substr(bfs.work, 1, instr(bfs.work, char(10)) - 1)
                      UNION
                      SELECT id AS dst FROM edges WHERE target = substr(bfs.work, 1, instr(bfs.work, char(10)) - 1)
                  ) u
                  WHERE instr(bfs.cset, char(10) || u.dst || char(10)) = 0
                    AND (
                        EXISTS (
                            SELECT 1 FROM edges ed
                            WHERE ed.id = u.dst
                              AND (instr(bfs.cset, char(10) || ed.source || char(10)) > 0
                                   OR instr(bfs.cset, char(10) || ed.target || char(10)) > 0)
                        )
                        OR (EXISTS (SELECT 1 FROM effective_support_groups g WHERE g.record_id = u.dst)
                            AND NOT EXISTS (
                                SELECT 1 FROM effective_support_groups g2
                                WHERE g2.record_id = u.dst
                                  AND NOT EXISTS (
                                      SELECT 1 FROM support_group_members m2
                                      WHERE m2.group_id = g2.group_id
                                        AND instr(bfs.cset, char(10) || m2.premise_id || char(10)) > 0
                                  )
                            ))
                    )
              ), '')
          FROM bfs
          WHERE bfs.work != ''
      ),
      final_state(cset) AS (
          SELECT cset FROM bfs WHERE work = '' LIMIT 1
      )
    SELECT r.id
    FROM records r, final_state fs
    WHERE instr(fs.cset, char(10) || r.id || char(10)) > 0;

CREATE VIEW live_records AS
    SELECT r.id, r.kind, r.origin,
           coalesce(n.type, CASE r.kind
               WHEN 'finding' THEN 'Finding'
               WHEN 'edge' THEN 'Relationship'
               WHEN 'analysis' THEN 'Analysis'
               WHEN 'lineage' THEN 'Lineage'
               ELSE r.kind END) AS record_type,
           coalesce(n.title, a.estimand, l.relation, f.statement, e.predicate) AS label,
           n.status,
           a.canonical_status,
           a.disposition
    FROM records r
    LEFT JOIN effective_nodes n ON n.id = r.id
    LEFT JOIN edges e ON e.id = r.id
    LEFT JOIN findings f ON f.id = r.id
    LEFT JOIN effective_analyses a ON a.analysis_id = r.id
    LEFT JOIN epistemic_lineage l ON l.edge_id = r.id
    WHERE r.id NOT IN (SELECT id FROM collapsed_records);

CREATE VIEW needs_review AS
    WITH group_stats AS (
        SELECT g.record_id,
               count(*) AS total_groups,
               sum(CASE WHEN EXISTS (
                   SELECT 1 FROM support_group_members m
                   WHERE m.group_id = g.group_id
                     AND m.premise_id IN (SELECT id FROM collapsed_records)
               ) THEN 1 ELSE 0 END) AS collapsed_groups
        FROM effective_support_groups g
        GROUP BY g.record_id
    )
    SELECT r.id AS record_id,
           r.kind,
           r.origin,
           CASE
               WHEN coalesce(gs.total_groups, 0) > 0 AND coalesce(gs.total_groups - gs.collapsed_groups, 0) = 0
                   THEN 'collapsed_support'
               WHEN coalesce(gs.collapsed_groups, 0) > 0 AND coalesce(gs.total_groups - gs.collapsed_groups, 0) > 0
                   THEN 'surviving_alternate'
               ELSE 'stale_or_contested'
           END AS support_status,
           coalesce(gs.total_groups, 0) AS total_groups,
           coalesce(gs.total_groups - gs.collapsed_groups, 0) AS surviving_groups,
           coalesce(gs.collapsed_groups, 0) AS collapsed_groups,
           CASE WHEN r.id NOT IN (SELECT id FROM collapsed_records) THEN 1 ELSE 0 END AS is_live,
           coalesce(
               (SELECT group_concat(l.relation || ':' || l.reason, '; ')
                FROM epistemic_lineage l
                WHERE l.target_id = r.id
                  AND l.relation = 'contradicts'
                  AND l.target_disposition = 'scoped_only'
                  AND l.edge_id NOT IN (SELECT id FROM collapsed_records)),
               CASE
                   WHEN coalesce(gs.total_groups, 0) > 0 AND coalesce(gs.total_groups - gs.collapsed_groups, 0) = 0
                       THEN 'All support groups collapsed due to withdrawn premises'
                   WHEN coalesce(gs.collapsed_groups, 0) > 0
                       THEN 'Degraded support: one or more support groups collapsed, alternate group survives'
                   ELSE 'Marked stale pending re-evaluation'
               END
           ) AS detail
    FROM records r
    LEFT JOIN group_stats gs ON gs.record_id = r.id
    LEFT JOIN effective_analyses a ON a.analysis_id = r.id
    WHERE r.id NOT IN (SELECT id FROM revoked_records)
      AND (
          coalesce(gs.collapsed_groups, 0) > 0
          OR a.canonical_status = 'stale'
          OR EXISTS (
              SELECT 1 FROM epistemic_lineage l
              WHERE l.target_id = r.id
                AND l.relation = 'contradicts'
                AND l.target_disposition = 'scoped_only'
                AND l.edge_id NOT IN (SELECT id FROM collapsed_records)
          )
      );

CREATE VIEW refined_records AS
    SELECT l.edge_id,
           l.seq_order,
           l.as_of,
           l.actor,
           l.source_id,
           l.target_id,
           r.kind AS target_kind,
           l.target_disposition,
           l.reason,
           l.reopen_trigger
    FROM epistemic_lineage l
    JOIN records r ON r.id = l.target_id
    WHERE l.relation = 'refines'
      AND l.target_id NOT IN (SELECT id FROM collapsed_records);

CREATE VIEW active_citations AS
    SELECT c.record_id, c.source_id
    FROM citations c
    WHERE c.record_id NOT IN (SELECT id FROM collapsed_records)
      AND c.source_id NOT IN (SELECT id FROM collapsed_records);

CREATE VIEW active_finding_subjects AS
    SELECT fs.finding_id, fs.subject_id
    FROM finding_subjects fs
    WHERE fs.finding_id NOT IN (SELECT id FROM collapsed_records)
      AND fs.subject_id NOT IN (SELECT id FROM collapsed_records);

CREATE VIEW active_decision_findings AS
    SELECT df.decision_id, df.finding_id
    FROM decision_findings df
    WHERE df.decision_id IN (SELECT id FROM current_decisions)
      AND df.finding_id NOT IN (SELECT id FROM collapsed_records);

CREATE VIEW source_taxonomy AS
    SELECT s.id,
           s.title,
           s.url,
           s.kind AS raw_kind,
           s.year,
           CASE
               WHEN s.url LIKE 'https://%' THEN 'external_url'
               WHEN s.url LIKE '%.json' THEN 'local_receipt_json'
               WHEN s.url LIKE 'workflow/%' OR s.url LIKE 'knowledge/%' THEN 'local_kb_registry'
               ELSE 'local_repo_doc'
           END AS provenance_class,
           CASE
               WHEN s.url LIKE 'https://%' OR lower(s.kind) LIKE '%paper%' OR lower(s.kind) LIKE '%literature%' OR lower(s.kind) LIKE '%blog%' OR lower(s.kind) LIKE '%documentation%' OR lower(s.kind) LIKE '%manual%' THEN 'literature'
               WHEN lower(s.kind) LIKE '%protocol%' OR lower(s.kind) LIKE '%charter%' OR lower(s.kind) LIKE '%spec%' THEN 'protocol_spec'
               WHEN lower(s.kind) LIKE '%synthesis%' OR lower(s.kind) LIKE '%review%' OR lower(s.kind) LIKE '%audit%' THEN 'synthesis_review'
               WHEN lower(s.kind) LIKE '%policy%' OR lower(s.kind) LIKE '%direction%' OR lower(s.kind) LIKE '%context%' OR lower(s.kind) LIKE '%observation%' OR lower(s.kind) LIKE '%inventory%' THEN 'system_policy_or_doc'
               ELSE 'measurement_receipt'
           END AS artifact_role,
           CASE
               WHEN s.url LIKE 'https://%' THEN 'external_literature'
               WHEN lower(s.kind) LIKE '%independent%' OR lower(s.kind) LIKE '%signed%' OR lower(s.kind) LIKE '%audit%' THEN 'independently_verified'
               WHEN lower(s.kind) LIKE '%protocol%' OR lower(s.kind) LIKE '%charter%' THEN 'protocol_or_proposal'
               WHEN s.id IN (SELECT id FROM collapsed_records) THEN 'superseded_source'
               ELSE 'locally_measured'
           END AS verification_status,
           CASE WHEN s.id NOT IN (SELECT id FROM collapsed_records) THEN 1 ELSE 0 END AS is_live
    FROM sources s;

CREATE VIEW epistemic_strata AS
    SELECT r.id,
           r.kind,
           coalesce(n.type, CASE r.kind
               WHEN 'finding' THEN 'Finding'
               WHEN 'edge' THEN 'Relationship'
               WHEN 'analysis' THEN 'Analysis'
               WHEN 'lineage' THEN 'Lineage'
               ELSE r.kind END) AS record_type,
           coalesce(n.domain, a.study, r.origin) AS domain_or_study,
           CASE WHEN r.id IN (SELECT id FROM collapsed_records) THEN 0 ELSE 1 END AS is_live,
           CASE
               WHEN r.id IN (SELECT id FROM collapsed_records) THEN 'historical_withdrawn'
               WHEN r.kind = 'finding' THEN 'measured_finding'
               WHEN r.kind = 'analysis' AND a.canonical_status = 'proved' THEN 'bounded_proof'
               WHEN r.kind = 'analysis' AND (a.canonical_status = 'refuted' OR a.disposition = 'not_promoted') THEN 'negative_constraint'
               WHEN r.kind = 'analysis' AND a.disposition = 'promoted' THEN 'promoted_capability'
               WHEN r.kind = 'analysis' THEN 'scoped_empirical'
               WHEN n.type IN ('Decision', 'Requirement') THEN 'current_policy'
               WHEN n.type = 'Hypothesis' THEN 'open_hypothesis'
               WHEN n.type IN ('ArchitectureFamily', 'Mechanism', 'Interface', 'Project') THEN 'design_vocabulary'
               WHEN n.type = 'Risk' THEN 'risk_register'
               WHEN n.type IN ('Source', 'HardwareConstraint', 'Experiment') THEN 'active_reference'
               ELSE 'active_relation_or_lineage'
           END AS stratum
    FROM records r
    LEFT JOIN effective_nodes n ON n.id = r.id
    LEFT JOIN effective_analyses a ON a.analysis_id = r.id;

CREATE VIEW dead_end_registry AS
    SELECT l.target_id AS record_id,
           l.target_kind AS record_kind,
           coalesce(a.study, x.id) AS study,
           l.target_disposition AS disposition,
           l.relation,
           l.reason,
           l.reopen_trigger,
           l.as_of,
           l.seq_order,
           l.evidence_path
    FROM epistemic_lineage l
    LEFT JOIN effective_analyses a ON a.analysis_id = l.target_id
    LEFT JOIN experiments x ON x.id = l.target_id
    WHERE l.target_disposition IN ('falsified', 'invalidated_methodology', 'superseded', 'retracted')
       OR l.relation IN ('falsifies', 'invalidates', 'supersedes')
    UNION ALL
    SELECT a.analysis_id AS record_id,
           'analysis' AS record_kind,
           a.study AS study,
           a.disposition,
           a.canonical_status AS relation,
           a.estimand || ' (' || a.challenger_arm || ' vs ' || a.control_arm || ')' AS reason,
           q.next_decision AS reopen_trigger,
           (SELECT value FROM metadata WHERE key = 'review_date') AS as_of,
           NULL AS seq_order,
           NULL AS evidence_path
    FROM effective_analyses a
    LEFT JOIN queue q ON q.study = a.study
    WHERE (a.disposition IN ('not_promoted', 'falsified', 'invalidated_methodology', 'superseded')
           OR a.canonical_status = 'refuted')
      AND NOT EXISTS (
          SELECT 1 FROM epistemic_lineage l
          WHERE l.target_id = a.analysis_id
            AND (l.target_disposition IN ('falsified', 'invalidated_methodology', 'superseded', 'retracted')
                 OR l.relation IN ('falsifies', 'invalidates', 'supersedes'))
      );

CREATE VIEW active_frontier AS
    SELECT sp.position,
           sp.id AS study,
           sp.family,
           sp.current_position,
           sp.work_window,
           sp.owner,
           sp.model,
           sp.policy_revision,
           sp.ram_bytes,
           sp.vram_bytes,
           sp.decision_gate,
           sp.next_decision,
           NOT EXISTS (
               SELECT 1 FROM prerequisites pr
               JOIN queue pq ON pq.study = pr.prerequisite
               WHERE pr.study = sp.id
                 AND pq.current_position NOT IN ('complete', 'pilot_verified')
                 AND NOT EXISTS (
                     SELECT 1 FROM epistemic_lineage wl
                     WHERE wl.relation = 'waives_prerequisite'
                       AND wl.source_id = sp.id
                       AND wl.target_id = pr.prerequisite
                       AND wl.edge_id NOT IN (SELECT id FROM collapsed_records)
                 )
           ) AS prerequisites_satisfied
    FROM study_plan sp
    WHERE sp.current_position IN ('ready', 'in_progress', 'waiting', 'blocked', 'pilot_verified')
       OR EXISTS (
           SELECT 1 FROM effective_analyses a
           WHERE a.study = sp.id
             AND a.disposition = 'active'
             AND a.analysis_id NOT IN (SELECT id FROM collapsed_records)
       );
