use serde_json::Value;
use std::{collections::{HashMap,HashSet},env,fs};
fn n(v:&Value)->Option<usize>{v.as_u64().and_then(|x|usize::try_from(x).ok())}
fn valid(p:&Value,s:&Value)->bool {
 match (p["kind"].as_str(),s["kind"].as_str()) {
 (Some("sudoku_board"),Some("sudoku_solution"))=>{
 let Some(b)=p["cells"].as_str() else{return false}; let Some(x)=s["cells"].as_str() else{return false}; let (b,x)=(b.as_bytes(),x.as_bytes());
 if b.len()!=81||x.len()!=81||b.iter().any(|c|!c.is_ascii_digit())||x.iter().any(|c|!(b'1'..=b'9').contains(c)) {return false}
 if (0..81).any(|i|b[i]!=b'0'&&b[i]!=x[i]){return false}
 for k in 0..9 {let row:HashSet<_>=(0..9).map(|j|x[k*9+j]).collect();let col:HashSet<_>=(0..9).map(|j|x[j*9+k]).collect(); let block:HashSet<_>=(0..9).map(|j|x[(k/3*3+j/3)*9+k%3*3+j%3]).collect(); if row.len()!=9||col.len()!=9||block.len()!=9{return false}} true
 },
 (Some("graph_coloring"),Some("coloring_solution"))=>{
 let (Some(nodes),Some(colors),Some(cs),Some(edges))=(n(&p["node_count"]),n(&p["color_count"]),s["colors"].as_array(),p["edges"].as_array()) else{return false};
 if cs.len()!=nodes||cs.iter().any(|v|n(v).is_none_or(|c|c>=colors)){return false}
 edges.iter().all(|e| {let Some(a)=e.as_array() else{return false}; if a.len()!=2{return false}; let (Some(u),Some(v))=(n(&a[0]),n(&a[1])) else{return false}; u<nodes&&v<nodes&&cs[u]!=cs[v]})
 },
 (Some("maze_path"),Some("path_solution"))=>{
 let (Some(h),Some(w),Some(walls),Some(path),Some(start),Some(end))=(n(&p["height"]),n(&p["width"]),p["walls"].as_array(),s["path"].as_array(),n(&p["start"]),n(&p["end"])) else{return false};
 let Some(size)=h.checked_mul(w) else{return false}; if h==0||w==0||walls.len()!=size||walls.iter().any(|x|!x.is_boolean())||path.is_empty()||n(&path[0])!=Some(start)||n(path.last().unwrap())!=Some(end){return false}
 let mut prev=None; for x in path {let Some(i)=n(x) else{return false};if i>=size||walls[i]!=false{return false} if let Some(j)=prev {let j:usize=j;if i/w!=j/w && !(i%w==j%w&&i.abs_diff(j)==w) {return false} if i/w==j/w && i.abs_diff(j)!=1{return false}} prev=Some(i)} true
 }, _=>false }
}
fn read(path:&str)->HashMap<String,Value>{let data=fs::read_to_string(path).unwrap();let mut out=HashMap::new(); for l in data.lines(){let v:Value=serde_json::from_str(l).unwrap();let id=v["id"].as_str().unwrap().to_owned();assert!(out.insert(id,v).is_none(),"duplicate id");}out}
fn controls(){
 let graph=serde_json::json!({"kind":"graph_coloring","node_count":2,"color_count":2,"edges":[[0,1]]});
 assert!(valid(&graph,&serde_json::json!({"kind":"coloring_solution","colors":[0,1]})));
 assert!(!valid(&graph,&serde_json::json!({"kind":"coloring_solution","colors":[0,0]})));
 assert!(!valid(&graph,&serde_json::json!({"kind":"coloring_solution","colors":[0,2]})));
 assert!(!valid(&graph,&serde_json::json!({"kind":"coloring_solution","colors":[0]})));
 let maze=serde_json::json!({"kind":"maze_path","height":2,"width":2,"start":1,"end":2,"walls":[false,false,false,false]});
 assert!(!valid(&maze,&serde_json::json!({"kind":"path_solution","path":[1,2]})));
 assert!(valid(&maze,&serde_json::json!({"kind":"path_solution","path":[1,0,2]})));
 assert!(!valid(&maze,&serde_json::json!({"kind":"path_solution","path":[1,0,4,2]})));
 assert!(!valid(&maze,&serde_json::json!({"kind":"coloring_solution","colors":[0,1]})));
 println!("independent malformed, range, edge, cross-task and row-wrap controls passed");
}
fn main(){controls();let a:Vec<_>=env::args().collect();assert!(a.len()>=3,"usage: checker DIR TASK [prediction-file]"); let base=&a[1];let task=&a[2];let cases=read(&format!("{base}/{task}.cases.jsonl"));let pairs=read(&format!("{base}/{task}.pairs.jsonl"));let keys=read(&format!("{base}/{task}.keys.jsonl")); assert_eq!(cases.len(),16);assert_eq!(cases.keys().collect::<HashSet<_>>(),pairs.keys().collect::<HashSet<_>>());assert_eq!(cases.keys().collect::<HashSet<_>>(),keys.keys().collect::<HashSet<_>>());
 let mut good=0; for (id,c) in &cases {let p=&c["case"];let pair=&pairs[id]["case"];let k=&keys[id];assert_eq!(&pair["puzzle"],p);let opts=pair["options"].as_array().unwrap();assert_eq!(opts.len(),2);let choice=n(&k["choice"]).unwrap();assert!(choice<2);assert_eq!(opts[choice],k["good"]);assert_eq!(opts[1-choice],k["broken"]);assert!(valid(p,&opts[choice]),"good invalid {id}");assert!(!valid(p,&opts[1-choice]),"broken valid {id}"); assert!(!valid(p,&serde_json::json!({"kind":"abstain"})));good+=1;}
 println!("{task}: {good} matched ids; all good valid, broken invalid, abstain invalid");
 if a.len()>3 {let preds=read(&a[3]);assert_eq!(cases.keys().collect::<HashSet<_>>(),preds.keys().collect::<HashSet<_>>()); let mut ok=0; let mut abstain=0; for(id,c)in &cases {let v=&preds[id];let pred=v.get("prediction").or_else(||v.get("output")).unwrap_or(v);if pred["kind"]=="abstain" {abstain+=1} else if pred["kind"]=="energy_pair" {if n(&pred["choice"])==n(&keys[id]["choice"]) {ok+=1}} else if valid(&c["case"],pred) {ok+=1}}println!("prediction: total={}, correct={}, abstain={}",preds.len(),ok,abstain);}
}
