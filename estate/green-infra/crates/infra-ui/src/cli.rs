use infra_ui::snapshot::ClusterSnapshot;
use std::path::PathBuf;

pub struct UiConfig {
    pub project: String,
    pub wal_path: Option<PathBuf>,
    pub endpoint: Option<String>,
    pub scene: Option<String>,
    pub simulate: bool,
    pub fabric: bool,
    pub fabric_data_dir: Option<PathBuf>,
    pub mock: bool,
    pub allow_live_mutations: bool,
}

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            project: "moiric".into(),
            wal_path: None,
            endpoint: None,
            scene: None,
            simulate: false,
            fabric: false,
            fabric_data_dir: None,
            mock: false,
            allow_live_mutations: false,
        }
    }
}

pub fn parse_cli() -> UiConfig {
    let mut args = std::env::args().skip(1);
    let mut cfg = UiConfig {
        scene: std::env::var("GREEN_INFRA_SCENE").ok(),
        simulate: std::env::var("GREEN_INFRA_SIMULATE").as_deref() == Ok("1"),
        fabric: std::env::var("GREEN_INFRA_FABRIC").as_deref() == Ok("1"),
        fabric_data_dir: std::env::var("FABRIC_DATA_DIR").ok().map(PathBuf::from),
        mock: std::env::var("GREEN_INFRA_MOCK").as_deref() == Ok("1"),
        ..UiConfig::default()
    };
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--project" => {
                if let Some(v) = args.next() {
                    cfg.project = v;
                }
            }
            "--wal" => {
                if let Some(v) = args.next() {
                    cfg.wal_path = Some(PathBuf::from(v));
                }
            }
            "--endpoint" => {
                if let Some(v) = args.next() {
                    cfg.endpoint = Some(v);
                }
            }
            "--scene" => {
                if let Some(v) = args.next() {
                    cfg.scene = Some(v);
                }
            }
            "--simulate" => cfg.simulate = true,
            "--fabric" => cfg.fabric = true,
            "--fabric-data-dir" => {
                if let Some(v) = args.next() {
                    cfg.fabric_data_dir = Some(PathBuf::from(v));
                }
            }
            "--mock" => cfg.mock = true,
            "--allow-live-mutations" => cfg.allow_live_mutations = true,
            _ => {}
        }
    }
    cfg
}

pub fn empty_placeholder(project: &str) -> ClusterSnapshot {
    ClusterSnapshot {
        project_id: project.to_owned(),
        source_label: "loading...".into(),
        total_monthly_cents: 0,
        budget_limit_cents: 4000,
        targets: Vec::new(),
        logs: Vec::new(),
    }
}

pub fn window_title(cfg: &UiConfig) -> String {
    if cfg.fabric {
        format!("green-infra cockpit (FABRIC) — {}", cfg.project)
    } else if let Some(s) = &cfg.scene {
        format!("green-infra cockpit (SCENE: {s}) — {}", cfg.project)
    } else if cfg.simulate {
        format!("green-infra cockpit (SIMULATE) — {}", cfg.project)
    } else if cfg.mock {
        format!("green-infra cockpit (MOCK) — {}", cfg.project)
    } else {
        format!("green-infra cockpit — {}", cfg.project)
    }
}
