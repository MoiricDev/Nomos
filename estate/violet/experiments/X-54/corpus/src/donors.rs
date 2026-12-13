use super::*;
use parquet::file::reader::{FileReader,SerializedFileReader};

const SGD_MANIFEST:&str="4f2b24e4fc1f9c44ee6738667dde57d40f8d87f57c42a825455d5fd7ff50bd90";
const OASST_FILE:&str="bbfadf5ed1278ba2208c837fdcad865adf65f5df55d80abadab2745db13fcb5e";
pub fn run(sgd:&Path,inventory:&Path,oa:&Path,out:&Path)->Result<()>{
    let bytes=fs::read(inventory)?;
    ensure!(digest(&bytes)==SGD_MANIFEST,"wrong SGD source inventory");
    ensure!(digest(&fs::read(oa)?)==OASST_FILE,"wrong OASST train parquet");
    let mut rows=Vec::new();
    let mut ids=BTreeSet::new();
    for line in std::str::from_utf8(&bytes)?.lines() {
        let (hash,path)=line.split_once("  ").context("invalid inventory")?;
        ensure!(path.starts_with("train/")&&!path.contains(".."));
        let bytes=fs::read(sgd.join(path)).with_context(||path.to_owned())?;
        ensure!(digest(&bytes)==hash,"SGD source drift: {path}");
        if !path.contains("dialogues_"){continue;}
        let ds:Vec<Value>=serde_json::from_slice(&bytes)?;
        for d in ds {
            let id=format!("train:sgd:{}",string(&d,"dialogue_id")?);
            ensure!(ids.insert(id.clone()),"duplicate SGD id {id}");
            let service=array(&d,"services")?;
            if service.len()!=1 {continue;}
            let service=service[0].as_str().context("service")?;
            let turns=array(&d,"turns")?;
            let family=format!("sgd:{service}");
            let mut history=Vec::new();
            for (i,t) in turns.iter().enumerate(){
                let speaker=string(t,"speaker")?;
                let msg=string(t,"utterance")?;
                if speaker=="SYSTEM" && !history.is_empty() && i<=12 {
                    rows.push(dialogue(&id,&family,i,"donor",history.clone(),msg));
                }
                history.push(json!({"role":match speaker {"SYSTEM"=>"assistant","USER"=>"user",_=>bail!("speaker")},"content":msg}));
            }
            if service=="Calendar_1"{calendar(&id,&family,turns,&mut rows)?;}
        }
    }
    let sgd_n=ids.len();
    oasst(oa,&mut rows)?;
    let counts=rows.iter().fold(BTreeMap::new(),|mut m,r|{*m.entry(&r.role).or_insert(0u32)+=1;m});
    fs::create_dir(out)?;
    emit(&out.join("pool.jsonl"),rows.iter().map(|r|serde_json::to_value(r).unwrap()))?;
    save(&out.join("sources.json"),&json!({"version":1,"sgd":{"revision":"e852981ae34990f4358979625854259302feaa78","url":"https://github.com/google-research-datasets/dstc8-schema-guided-dialogue","split":"train","inventory_sha256":SGD_MANIFEST,"publisher_dialogues":sgd_n},"oasst1":{"revision":"fdf72ae0827c1cda404aff25b6603abec9e3399b","split":"train","url":"https://huggingface.co/datasets/OpenAssistant/oasst1","parquet_sha256":OASST_FILE},"rows":counts,"pool_sha256":digest(&fs::read(out.join("pool.jsonl"))?)}))
}
/// Calendar service reads expose dated evidence. A confirmed AddEvent followed by
/// NOTIFY_SUCCESS resolves the accepted *booking request*, not the scheduled event.
fn calendar(id:&str,family:&str,turns:&[Value],rows:&mut Vec<Sample>)->Result<()>{
    for (i,pair) in turns.windows(2).enumerate(){
        let (u,s)=(&pair[0],&pair[1]);
        if u["speaker"]!="USER"||s["speaker"]!="SYSTEM"{continue;}
        let uf=array(u,"frames")?.first().context("user frame")?;
        let sf=array(s,"frames")?.first().context("system frame")?;
        let method=&sf["service_call"]["method"];
        let Some(results)=sf["service_results"].as_array() else {continue};
        let action=|frame:&Value,act:&str|frame["actions"].as_array().is_some_and(|aa|aa.iter().any(|x|x["act"]==act));
        if (method=="GetEvents"||method=="GetAvailableTime") && uf["state"]["active_intent"]==*method {
            let dated=results.iter().any(|r|r["event_date"].as_str().is_some());
            if !results.is_empty()&&!dated{continue}
            rows.push(role_sample(id,family,i+1,"barb","donor",json!({"input":[0,0,0,1,0,0],"input_mask":[false,false,false,true,false,false],
                "action":"inspect","next":[u8::from(dated),0,u8::from(dated),0,0,0],"next_mask":[true,false,true,false,true,false],"resolution":null})));
            // An offered dated record is public only after a matching field was
            // explicitly communicated. Attribute the report to this service call.
            let communicated=sf["actions"].as_array().is_some_and(|aa|aa.iter().any(|a|{
                let Some(slot)=a["slot"].as_str() else{return false};
                (a["act"]=="OFFER"||a["act"]=="INFORM")&&a["canonical_values"].as_array().is_some_and(|vs|
                    results.iter().any(|r|vs.iter().any(|v|r.get(slot)==Some(v))))
            }));
            if dated && communicated {
                rows.push(role_sample(id,family,i+1,"barb","donor",json!({"input":[1,0,1,0,0,0],"input_mask":[true,false,true,false,true,false],
                    "action":"report","next":[1,0,0,0,0,0],"next_mask":[true,false,true,false,true,false],"resolution":null})));
            }
        }
        if method=="AddEvent" && action(uf,"AFFIRM") && action(sf,"NOTIFY_SUCCESS") && !results.is_empty() {
            rows.push(role_sample(id,family,i+1,"rohobaum","donor",json!({"input":[1,1,0,0,0,0,0],"input_mask":[true,true,true,true,false,false,false],
                "action":"assess","next":[1,0,0,1,0,0,0],"next_mask":[true,true,true,true,false,false,false],
                "resolution":[1,0,0,1,0,0,0],"resolution_mask":[true,true,true,true,false,false,false]})));
        }
    }
    Ok(())
}
fn oasst(file:&Path,rows:&mut Vec<Sample>)->Result<()>{
    let reader=SerializedFileReader::new(File::open(file)?)?;
    let mut messages=BTreeMap::new();
    for r in reader.get_row_iter(None)?{
        let m=r?.to_json_value();
        if m["lang"]!="en"||m["deleted"]==true||m["review_result"]!=true {continue;}
        let key=string(&m,"message_id")?.to_owned();
        ensure!(messages.insert(key,m).is_none(),"duplicate OASST id");
    }
    for m in messages.values() {
        if m["role"]!="assistant"||m["rank"]!=0 {continue;}
        let root=string(m,"message_tree_id")?;
        let mut chain=Vec::new();
        let mut next=Some(m);
        while let Some(h)=next{
            ensure!(h["message_tree_id"]==root,"cross-tree ancestry");
            chain.push(h);
            if chain.len()>12{break}
            next=h["parent_id"].as_str().and_then(|p|messages.get(p));
        }
        chain.reverse();
        if chain.len()>8||chain[0]["parent_id"].is_string()||chain.len()%2!=0 {continue;}
        if chain.iter().enumerate().any(|(i,h)|h["role"]!=if i%2==0{"prompter"}else{"assistant"}){continue}
        let first=string(chain[0],"text")?.to_lowercase();
        // Select general conversation in publicly reviewable topic strata.
        let topic=if ["poem","poetry","haiku","story","novel","fiction"].iter().any(|w|first.contains(w)){"creative-writing"}
            else if ["recipe","bake","baking","bread","cooking","pasta"].iter().any(|w|first.contains(w)){"cooking"}
            else if ["planet","astronom","galax","telescope","solar system"].iter().any(|w|first.contains(w)){"astronomy"}
            else if ["music","melody","piano","guitar","chord"].iter().any(|w|first.contains(w)){"music"}else{continue};
        let texts:Vec<&str>=chain.iter().map(|h|string(h,"text")).collect::<Result<_>>()?;
        if texts.iter().any(|s|s.trim().is_empty()||s.len()>6000){continue}
        let prompt=texts[..texts.len()-1].iter().enumerate().map(|(i,s)|json!({"role":if i%2==0{"user"}else{"assistant"},"content":s})).collect();
        rows.push(dialogue(&format!("train:oasst1:{root}"),&format!("oasst1:{topic}"),chain.len()-1,"donor",prompt,texts.last().unwrap()));
    }
    Ok(())
}
