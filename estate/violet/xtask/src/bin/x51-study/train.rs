use super::*;
use serde_json::{Value, json};

fn input(event: Value) -> Value {
    json!({"kind":"event","event":event})
}

pub(super) fn generate(directory: &Path) -> Result<()> {
    fs::create_dir(directory)?;
    for (family, item) in [
        ("first-report", "pump"),
        ("source-conflict", "valve"),
        ("requested-inspection", "seal"),
        ("repeat-watch", "gasket"),
    ] {
        for (index, (estimate, next)) in [
            ("2026-12-02", "2026-12-04"),
            ("2026-12-05", "2026-12-07"),
            ("2026-12-09", "2026-12-10"),
        ]
        .iter()
        .enumerate()
        {
            let tick = || input(json!({"kind":"tick","item":item}));
            let check =
                || json!({"kind":"text","text":format!("Check the transit time for the {item}.")});
            let obs = |source: &str, revision: u64, date: &str| {
                input(
                    json!({"kind":"observation","item":item,"source":source,"source_revision":revision,"estimate":date}),
                )
            };
            let mut inputs =
                vec![json!({"kind":"text","text":format!("We need the {item} by Friday.")})];
            let sequence = match family {
                "first-report" => vec![obs("depot", 1, estimate), tick()],
                "source-conflict" => vec![
                    obs("carrier", 1, estimate),
                    obs("depot", 1, next),
                    tick(),
                    obs("depot", 2, estimate),
                ],
                "requested-inspection" => vec![check(), tick(), obs("depot", 1, estimate), tick()],
                "repeat-watch" => vec![
                    obs("depot", 1, estimate),
                    obs("depot", 2, next),
                    tick(),
                    tick(),
                ],
                _ => unreachable!(),
            };
            inputs.extend(sequence);
            let id = format!("tr-{family}-{index}");
            let events: Vec<_> = inputs
                .into_iter()
                .enumerate()
                .map(|(i, input)| json!({"id":format!("{id}-e{i}"),"input":input}))
                .collect();
            let mut bytes = serde_json::to_vec_pretty(
                &json!({"version":1,"date":"2026-11-30","events":events}),
            )?;
            bytes.push(b'\n');
            fs::write(directory.join(format!("{id}.json")), bytes)?;
        }
    }
    Ok(())
}
