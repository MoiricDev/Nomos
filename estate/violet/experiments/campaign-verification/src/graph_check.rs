use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs;
use violet_campaign_verification::{shortest_paths, topology_witnesses, rooted_isomorphic};

type Edge = (usize,usize);
#[derive(Clone)]
struct Graph { n:usize, edges:Vec<Edge>, src:usize, dst:usize }
fn number(v:&Value) -> Result<usize,String> { v.as_u64().and_then(|x| usize::try_from(x).ok()).ok_or("bad integer".into()) }
fn member<'a>(v:&'a Value,k:&str)->Result<&'a Value,String> { v.get(k).ok_or_else(||format!("missing {k}")) }
fn array<'a>(v:&'a Value)->Result<&'a Vec<Value>,String> { v.as_array().ok_or("bad array".into()) }
fn edges(v:&Value)->Result<Vec<Edge>,String> { array(v)?.iter().map(|e| {let a=array(e)?; if a.len()!=2{return Err("bad edge".into())} Ok((number(&a[0])?,number(&a[1])?))}).collect() }
fn graph(v:&Value)->Result<Graph,String> { Ok(Graph{n:number(member(v,"vertices")?)?,edges:edges(member(v,"edges")?)?,src:number(member(v,"source")?)?,dst:number(member(v,"target")?)?}) }
fn public(path:&str)->Result<HashMap<String,Graph>,String> {
    let text=fs::read_to_string(path).map_err(|_|"read public")?;
    let mut out=HashMap::new();
    for l in text.lines() { let v:Value=serde_json::from_str(l).map_err(|_|"parse public")?;
        let id=member(&v,"id")?.as_str().ok_or("bad id")?.to_string();
        if out.insert(id,graph(member(&v,"case")?)?).is_some(){return Err("duplicate public id".into())}
    } Ok(out)
}
fn original(g:&Graph, map:&[usize])->Result<Graph,String> {
    if map.len()!=g.n || map.iter().any(|&x|x>=g.n) || map.iter().copied().collect::<HashSet<_>>().len()!=g.n || g.src>=g.n || g.dst>=g.n {return Err("bad relabeling".into())}
    if g.edges.iter().any(|&(u,v)|u>=g.n || v>=g.n){return Err("edge range".into())}
    Ok(Graph{n:g.n,edges:g.edges.iter().map(|&(u,v)|(map[u],map[v])).collect(),src:map[g.src],dst:map[g.dst]})
}
fn signature(g:&Graph)->Vec<(usize,usize,bool,bool)> {
    let mut out=vec![(0,0,false,false);g.n];
    for &(u,v) in &g.edges {out[u].0+=1;out[v].1+=1;}
    out[g.src].2=true;out[g.dst].3=true;out.sort();out
}
fn check(plan:&str, pubfile:&str)->Result<(Vec<Graph>,HashMap<String,usize>),String> {
    let p:Value=serde_json::from_str(&fs::read_to_string(plan).map_err(|_|"read plan")?).map_err(|_|"parse plan")?;
    let mut public=public(pubfile)?;
    let mut all=Vec::new();let mut counts=HashMap::new();
    for root in array(member(&p,"roots")?)? {
        let stratum=member(root,"stratum")?.as_str().ok_or("bad stratum")?;
        *counts.entry(stratum.to_string()).or_insert(0)+=1;
        let qs=array(member(root,"queries")?)?; if qs.len()!=2 {return Err("pair size".into())}
        let mut pair=Vec::new();let mut answers=Vec::new();
        for q in qs {
            let id=member(q,"id")?.as_str().ok_or("bad id")?;
            let g=public.remove(id).ok_or("missing/duplicate ID")?;
            if !(16..=24).contains(&g.n) {return Err("vertex range".into())}
            if g.edges.iter().any(|&(u,v)|u==v) {return Err("self-loop".into())}
            let map:Vec<usize>=array(member(q,"new_to_original")?)?.iter().map(number).collect::<Result<_,_>>()?;
            let g=original(&g,&map)?;
            let key:Vec<usize>=array(member(q,"canonical_key")?)?.iter().map(number).collect::<Result<_,_>>()?;
            if key.len()!=g.n+3 || key[0]!=g.n || key[1]>=g.n || key[2]>=g.n {return Err("bad canonical key".into())}
            let mut canonical=Vec::new();
            for u in 0..g.n { if key[u+3] >> g.n != 0 {return Err("bad canonical bits".into())} for v in 0..g.n {if key[u+3] & (1<<v)!=0 {canonical.push((u,v));}} }
            if !rooted_isomorphic(g.n,&g.edges,g.src,g.dst,&canonical,key[1],key[2])? {return Err("canonical projection mismatch".into())}
            let dist=shortest_paths(g.n,&g.edges)?[g.src][g.dst];
            let claimed=if member(q,"distance")?.is_null(){None}else{Some(number(member(q,"distance")?)?)};
            if dist!=claimed || member(q,"reachable")?.as_bool()!=Some(dist.is_some()) {return Err("closure or distance mismatch".into())}
            answers.push(dist);pair.push(g);
        }
        if answers.iter().filter(|x|x.is_some()).count()!=1 {return Err("class pair".into())}
        let positive=answers.iter().position(Option::is_some).ok_or("no positive")?;
        let neg=1-positive;
        let dist=answers[positive].unwrap();
        if dist!=number(member(root,"positive_distance")?)? || match stratum {"train"|"matched"|"topology"=>!(2..=4).contains(&dist),"depth"=>!(6..=12).contains(&dist),_=>true} {return Err("stratum distance".into())}
        let a=&pair[positive];let b=&pair[neg];
        if a.n!=b.n || a.src!=b.src || a.dst!=b.dst {return Err("pair endpoint".into())}
        let ea:HashSet<_>=a.edges.iter().copied().collect();let eb:HashSet<_>=b.edges.iter().copied().collect();
        let removed:HashSet<_>=edges(member(root,"removed")?)?.into_iter().collect();let inserted:HashSet<_>=edges(member(root,"inserted")?)?.into_iter().collect();
        let removed_vec:Vec<_>=removed.iter().copied().collect();
        if removed_vec.len()!=2 || [removed_vec[0].0,removed_vec[0].1,removed_vec[1].0,removed_vec[1].1].into_iter().collect::<HashSet<_>>().len()!=4 {return Err("switch endpoints".into())}
        if removed.len()!=2 || inserted.len()!=2 || ea.difference(&eb).copied().collect::<HashSet<_>>()!=removed || eb.difference(&ea).copied().collect::<HashSet<_>>()!=inserted {return Err("edge switch".into())}
        let mut deg_a=vec![(0,0);a.n];let mut deg_b=deg_a.clone();
        for &(u,v) in &a.edges {deg_a[u].0+=1;deg_a[v].1+=1} for &(u,v) in &b.edges {deg_b[u].0+=1;deg_b[v].1+=1}
        let reciprocal = ea.iter().filter(|&&(u,v)|u<v && ea.contains(&(v,u))).count();
        if reciprocal!=number(member(root,"reciprocated_dyads")?)? || reciprocal!=eb.iter().filter(|&&(u,v)|u<v && eb.contains(&(v,u))).count() {return Err("reciprocal dyad mismatch".into())}
        if deg_a!=deg_b || ea.contains(&(a.src,a.dst)) || eb.contains(&(a.src,a.dst)) {return Err("degree or direct-edge violation".into())}
        if stratum=="topology" {
            let modules:Vec<[usize;4]>=array(member(root,"fork_join_modules")?)?.iter().map(|v| {let x:Vec<usize>=array(v)?.iter().map(number).collect::<Result<_,_>>()?;x.try_into().map_err(|_|"bad module".into())}).collect::<Result<_,String>>()?;
            let witness=member(root,"topology_witness")?;
            let routes:Vec<Vec<usize>>=array(member(witness,"branch_routes")?)?.iter().map(|v|array(v)?.iter().map(number).collect()).collect::<Result<_,_>>()?;
            if !topology_witnesses(a.n,&a.edges,a.src,a.dst,&modules,&routes)? {return Err("disconnected topology".into())}
            let d=shortest_paths(a.n,&a.edges)?;
            let declared=array(member(witness,"modules_on_shortest_route")?)?;
            if declared.len()!=2{return Err("shortest-route flags".into())}
            for (i,m) in modules.iter().enumerate() {
                let on_shortest=match (d[a.src][m[0]],d[m[3]][a.dst]) {(Some(x),Some(y))=>x+2+y==dist,_=>false};
                if declared[i].as_bool()!=Some(on_shortest) {return Err("shortest-route flag mismatch".into())}
                if on_shortest {*counts.entry(format!("topology_module_{}_on_shortest",i+1)).or_insert(0)+=1;}
            }
        }
        all.extend(pair);
    }
    if !public.is_empty(){return Err("unassigned public cases".into())}
    Ok((all,counts))
}
pub fn run(train_plan:&str,train_public:&str,dev_plan:&str,dev_public:&str)->Result<(),String>{
    let (train,tc)=check(train_plan,train_public)?;let (dev,dc)=check(dev_plan,dev_public)?;
    let mut groups:HashMap<(usize,usize,Vec<(usize,usize,bool,bool)>),Vec<&Graph>>=HashMap::new();
    for g in &train {groups.entry((g.n,g.edges.len(),signature(g))).or_default().push(g)}
    let mut comparisons=0usize;
    for g in &dev {if let Some(candidates)=groups.get(&(g.n,g.edges.len(),signature(g))) {for t in candidates {comparisons+=1;if rooted_isomorphic(g.n,&g.edges,g.src,g.dst,&t.edges,t.src,t.dst)?{return Err("cross-split graph equivalent".into())}}}}
    println!("{}",serde_json::json!({"train_cases":train.len(),"development_cases":dev.len(),"train_strata":tc,"development_strata":dc,"cross_split_candidate_pairs":comparisons,"cross_split_isomorphic_pairs":0}));
    Ok(())
}
