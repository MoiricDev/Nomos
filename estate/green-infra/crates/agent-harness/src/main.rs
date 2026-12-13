#![forbid(unsafe_code)]

use agent_harness::runner::{HarnessConfig, execute_task};
use std::path::PathBuf;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let mut ctrl = "http://[fd10:100::1]:8080".to_owned();
    let mut lease = String::new();
    let mut work_dir = PathBuf::from("/tmp/green-agent-work");
    let mut goal = "health probe".to_owned();

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--ctrl" => {
                if let Some(v) = args.next() {
                    ctrl = v;
                }
            }
            "--lease" => {
                if let Some(v) = args.next() {
                    lease = v;
                }
            }
            "--work-dir" => {
                if let Some(v) = args.next() {
                    work_dir = PathBuf::from(v);
                }
            }
            "--goal" => {
                if let Some(v) = args.next() {
                    goal = v;
                }
            }
            _ => {}
        }
    }

    let cfg = HarnessConfig::new(ctrl, lease, work_dir);
    let fsm = execute_task(&cfg, goal, vec!["/bin/echo".into(), "agent-ok".into()]).await?;
    println!("{}", serde_json::to_string_pretty(&fsm.trajectory)?);
    Ok(())
}
