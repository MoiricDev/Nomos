use serde_json::json;
use std::{
    env,
    fs::OpenOptions,
    io::{Read, Write},
};
fn main() {
    let path = env::args().nth(1).expect("private destination");
    let mut rng = std::fs::File::open("/dev/urandom").unwrap();
    let mut cases = Vec::new();
    for _ in 0..12 {
        let mut b = [0u8; 16];
        rng.read_exact(&mut b).unwrap();
        let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
        let s = &h[..8];
        let entity = format!("entity-{s}");
        let other = format!("other-{s}");
        let relation = format!("attribute-{s}");
        let old = format!("old-{s}");
        let new = format!("new-{s}");
        let base = format!("base-{s}");
        let corr = format!("correction-{s}");
        let spoof = format!("spoof-{s}");
        let evt = |id: &str,
                   observed: u64,
                   effective: u64,
                   e: &str,
                   value: &str,
                   sup: Option<&str>| {
            let mut v = json!({"id":id,"observed":observed,"effective":effective,"source":"authority","entity":e,"relation":relation,"object":value});
            if let Some(x) = sup {
                v["supersedes"] = json!(x);
            }
            v
        };
        let a = evt(&base, 10, 10, &entity, &old, None);
        let b = evt(&corr, 20, 20, &entity, &new, Some(&base));
        let mut c = evt(&spoof, 30, 20, &entity, &old, Some(&base));
        c["source"] = json!("untrusted");
        let u = evt(&format!("unrelated-{s}"), 11, 11, &other, &old, None);
        cases.push(json!({"old":old,"new":new,"entity":entity,"relation":relation,"other":other,"base":a,"correction":b,"spoof":c,"unrelated":u}));
    }
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .unwrap();
    f.write_all(serde_json::to_string(&cases).unwrap().as_bytes())
        .unwrap();
    f.sync_all().unwrap();
}
