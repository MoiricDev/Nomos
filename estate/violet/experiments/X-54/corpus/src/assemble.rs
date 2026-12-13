use super::*;
use std::collections::VecDeque;

/// Deterministic per-family queues; prefer distinct conversations within each
/// family before admitting second turns. A hash tie is resolved by row bytes.
fn select(pool:&[Sample],role:&str,origin:&str,n:usize,source:Option<&str>)->Result<Vec<Sample>>{
    let mut groups=BTreeMap::<String,Vec<_>>::new();
    let mut seen=BTreeSet::new();
    for r in pool.iter().filter(|r|r.role==role&&r.origin==origin&&source.is_none_or(|p|r.family.starts_with(p))) {
        ensure!(r.episode.starts_with("train:"),"non-Train episode in upload pool");
        let key=serde_json::to_vec(&r.row)?;
        if seen.insert(digest(&key)){
            groups.entry(r.family.clone()).or_default().push((digest(&serde_json::to_vec(r)?),r));
        }
    }
    let mut queues=Vec::new();
    for (_,mut g) in groups {
        g.sort_by(|a,b|a.0.cmp(&b.0));
        let mut used=BTreeSet::new();
        let (first,rest):(Vec<_>,Vec<_>)=g.into_iter().partition(|(_,r)|used.insert(r.episode.as_str()));
        queues.push(first.into_iter().chain(rest).map(|(_,r)|r).collect::<VecDeque<_>>());
    }
    let mut out=Vec::new();
    while out.len()<n{
        let start=out.len();
        for q in &mut queues {
            if let Some(r)=q.pop_front(){out.push(r.clone());}
            if out.len()==n {break;}
        }
        ensure!(out.len()>start,"insufficient {origin} {role} rows: {} vs {n}",out.len());
    }
    Ok(out)
}
pub fn write(arm:&str,pool:&Path,replay:Option<&Path>,interactive:Option<&Path>,out:&Path)->Result<()>{
    let donors=samples(pool)?;
    let replay=replay.map(samples).transpose()?.unwrap_or_default();
    let interactive=interactive.map(samples).transpose()?.unwrap_or_default();
    ensure!(!out.exists(),"destination exists");
    let staging=out.with_extension(format!("staging-{}",std::process::id()));
    fs::create_dir(&staging)?;
    let result=(||{
        let mut metadata=Vec::new();
        for (role,n) in [("dialogue",384),("barb",96),("rohobaum",96)] {
            let nd=if arm=="a"{n}else{n/2};
            let mut rows=if role=="dialogue" {
                let mut sg=select(&donors,role,"donor",nd/2,Some("sgd:"))?;
                sg.extend(select(&donors,role,"donor",nd/2,Some("oasst1:"))?);
                sg
            }else{select(&donors,role,"donor",nd,None)?};
            if arm!="a"{rows.extend(select(&replay,role,"replay",if arm=="b"{n/2}else{n/4},None)?);}
            if arm=="c"{rows.extend(select(&interactive,role,"interactive",n/4,None)?);}
            // Source-specific selection is nested across arms; deterministic mix order
            // avoids presenting each donor or harness block as a curriculum artifact.
            rows.sort_by_cached_key(|r|digest(&serde_json::to_vec(r).unwrap()));
            let file=format!("{role}.jsonl");
            emit(&staging.join(&file),rows.iter().map(|r|r.row.clone()))?;
            let provenance=format!("{role}.provenance.jsonl");
            let mut counts=BTreeMap::<(&str,&str),usize>::new();
            emit(&staging.join(&provenance),rows.iter().map(|r|{
                *counts.entry((&r.origin,&r.family)).or_default()+=1;
                json!({"episode":r.episode,"family":r.family,"turn":r.turn,"role":r.role,"origin":r.origin,"sha256":digest(&serde_json::to_vec(&r.row).unwrap())})
            }))?;
            metadata.push(json!({"role":role,"rows":rows.len(),"sha256":digest(&fs::read(staging.join(file))?),
                "provenance_sha256":digest(&fs::read(staging.join(provenance))?),"counts":counts.into_iter().map(|((o,f),n)|json!({"origin":o,"family":f,"rows":n})).collect::<Vec<_>>()}));
        }
        save(&staging.join("manifest.json"),&json!({"version":1,"split":"train","arm":arm,"seeds":[17,41,73],"roles":metadata}))?;
        fs::rename(&staging,out)?;
        Ok(())
    })();
    if result.is_err(){fs::remove_dir_all(&staging)?;}
    result
}
