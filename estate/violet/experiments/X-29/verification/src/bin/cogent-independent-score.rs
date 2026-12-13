use serde_json::{json,Value};
use std::{collections::BTreeMap,env,fs};
fn main(){
 let a:Vec<_>=env::args().collect();assert_eq!(a.len(),3);
 let truth:Vec<Value>=serde_json::from_slice(&fs::read(&a[1]).unwrap()).unwrap();assert_eq!(truth.len(),96);
 let keys:BTreeMap<&str,&Value>=truth.iter().map(|x|(x["id"].as_str().unwrap(),x)).collect();assert_eq!(keys.len(),96);
 let arms=["flat_off","flat_on","structured_off","structured_on","general_control"];
 let rows:Vec<Value>=fs::read_to_string(&a[2]).unwrap().lines().map(|x|serde_json::from_str(x).unwrap()).collect();let mut seen=BTreeMap::new();let mut totals=BTreeMap::<String,(u64,u64,u64,u64)>::new();
 for x in &rows {let id=x["id"].as_str().unwrap();let arm=x["arm"].as_str().unwrap();assert!(keys.contains_key(id)&&arms.contains(&arm));assert_eq!(x["dataset"],"cogent_raw_image");assert!(seen.insert((id,arm),x).is_none());}
 for (id,t) in keys{let c=&t["case"];for arm in arms{let row=seen.get(&(id,arm));let missing=row.is_none();let valid=row.is_some_and(|x|x["status"]=="answered"&&x["prediction"].is_string());let good=row.is_some_and(|x|valid&&x["prediction"]==c["answer"]);for group in [format!("{arm}/all"),format!("{arm}/{}/{}",c["split"].as_str().unwrap(),c["focus"]["shape"].as_str().unwrap())]{let e=totals.entry(group).or_default();e.0+=1;e.1+=u64::from(valid);e.2+=u64::from(good);e.3+=u64::from(missing)}}}
 println!("{}",serde_json::to_string_pretty(&json!({"counts_assigned_valid_exact_missing":totals,"scope":"descriptive native source only; source lineage and competent comparator not qualified"})).unwrap());
}
