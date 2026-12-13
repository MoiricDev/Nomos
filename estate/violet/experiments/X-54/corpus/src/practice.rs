use super::*;
use chrono::{Days,NaiveDate};
use std::process::Command;

fn text(id:&str,s:&str)->Value{json!({"id":id,"input":{"kind":"text","text":s}})}
fn event(id:&str,e:Value)->Value{json!({"id":id,"input":{"kind":"event","event":e}})}
fn obs(id:&str,item:&str,source:&str,revision:usize,estimate:&str)->Value {
    event(id,json!({"kind":"observation","item":item,"source":source,"source_revision":revision,"estimate":estimate}))
}
pub fn fixtures(out:&Path)->Result<()>{
    fs::create_dir(out)?;
    let mut manifest=Vec::new();
    for fam in ["initial-report","closed-task-revision","conflict-resolution","amend","cancel","status"]{
        for variant in 0..32 {
            let anchor=NaiveDate::from_ymd_opt(2027,1,4).unwrap()+Days::new(variant*3);
            let date=|d| (anchor+Days::new(d)).to_string();
            let item=["part","pump","valve","seal","bearing","filter","motor","cable"][(variant/4) as usize];
            let deadline=date(4);
            let estimate=date(if variant%2==0{3}else{7});
            let mut e=vec![text("request",&format!("We need the {item} by {deadline}.")),text("confirm","yes")];
            if fam!="status" {
                e.extend([text("check",&format!("Please check transit for the {item}.")),text("confirm-check","yes")]);
            }
            match fam {
                "closed-task-revision" => e.extend([obs("estimate",item,"carrier",1,&date(3)),
                    event("close",json!({"kind":"close_task","item":item})),obs("revision",item,"carrier",2,&estimate)]),
                "conflict-resolution"=> e.extend([obs("first",item,"carrier",1,&date(2)),obs("contradiction",item,"depot",1,&date(8)),
                    obs("resolution",item,"depot",2,&date(2))]),
                "amend"=>e.extend([text("amend",&format!("Move the deadline for the {item} to {}.",date(9))),text("confirm-amend","yes"),obs("estimate",item,"carrier",1,&estimate)]),
                "cancel"=>e.extend([text("cancel",&format!("Cancel the commitment for the {item}.")),text("confirm-cancel","yes"),obs("estimate",item,"carrier",1,&estimate)]),
                "initial-report"=>e.push(obs("estimate",item,"carrier",1,&estimate)),
                "status"=>{},
                _=>unreachable!(),
            }
            e.push(text("question",&format!("What is the status of the {item}?")));
            let file=format!("{fam}-{variant:02}.json");
            save(&out.join(&file),&json!({"version":1,"date":date(0),"events":e}))?;
            manifest.push(json!({"file":file,"item":item,"split":"train","episode":format!("train:metron:{fam}:{variant:02}"),"family":format!("metron:{fam}"),"sha256":digest(&fs::read(out.join(&file))?)}));
        }
    }
    emit(&out.join("fixtures.jsonl"),manifest)
}
pub fn project(role:&str,item:&str,visible:&Value)->Result<Value>{
    match role {
        "barb"=>{let v=array(visible,"features")?;ensure!(v.len()==6);Ok(json!(v))}
        "rohobaum"=>public(&visible["public_before"],item),
        _=>bail!("unknown role {role}"),
    }
}
fn public(state:&Value,item:&str)->Result<Value>{
    let commitments=state["commitments"].as_object().context("missing public commitments")?;
    let reports=state["reports"].as_object().context("missing public reports")?;
    let dispute=array(state,"disputed")?.iter().any(|e|e==item);
    let c=commitments.get(item);
    let status=c.map(|v|string(v,"status")).transpose()?;
    ensure!(status.is_none_or(|s|matches!(s,"active"|"cancelled"|"fulfilled")),"unknown status {status:?}");
    let estimate=reports.get(item);
    let gap=if let (Some(c),Some(r))=(c,estimate) {
        let deadline=NaiveDate::parse_from_str(string(c,"deadline")?,"%Y-%m-%d")?;
        let estimate=NaiveDate::parse_from_str(r.as_str().context("report date string")?,"%Y-%m-%d")?;
        ((estimate-deadline).num_days() as f64 / 30.).clamp(-1.,1.)
    }else{0.};
    Ok(json!([u8::from(c.is_some()),u8::from(status==Some("active")),u8::from(status==Some("cancelled")),u8::from(status==Some("fulfilled")),u8::from(estimate.is_some()),u8::from(dispute),gap]))
}
pub fn export(xtask:&Path,fixtures:&Path,out:&Path)->Result<()>{
    let fixture_manifest=jsonlines(&fixtures.join("fixtures.jsonl"))?;
    let mut all=Vec::new();
    fs::create_dir(out)?;
    let raw=out.join("traces");
    fs::create_dir(&raw)?;
    for f in fixture_manifest {
        let path=fixtures.join(string(&f,"file")?);
        let hash=digest(&fs::read(&path)?);
        ensure!(f["split"]=="train"&&f["sha256"]==hash,"fixture drift");
        let res=Command::new(xtask).args(["holarchy","practice","--scenario"]).arg(&path).output()?;
        ensure!(res.status.success(),"{path:?}: {}",String::from_utf8_lossy(&res.stderr));
        let dest=raw.join(format!("{hash}.jsonl"));
        fs::write(&dest,res.stdout)?;
        for r in jsonlines(&dest)? {
            ensure!(r["source_sha256"]==hash,"unbound practice output");
            all.extend(convert(&f,&r,"replay")?);
        }
    }
    emit(&out.join("pool.jsonl"),all.iter().map(|r|serde_json::to_value(r).unwrap()))
}
pub fn convert(f:&Value,r:&Value,origin:&str)->Result<Vec<Sample>>{
    let id=string(f,"episode")?;
    let family=string(f,"family")?;
    let item=string(f,"item")?;
    let turn=usize::try_from(r["turn"].as_u64().context("turn")?)?;
    let input=&r["input"];
    let target=&r["target"];
    let role=string(r,"role")?;
    let example=match role {
        "barb"=>role_sample(id,family,turn,role,origin,json!({"input":project(role,item,input)?,"action":target["action"],"next":target["successor"],"resolution":null})),
        "rohobaum"=>role_sample(id,family,turn,role,origin,json!({"input":project(role,item,input)?,"action":"assess","next":public(&target["public_after"],item)?,"resolution":public(&target["public_final"],item)?})),
        "dialogue"=>{
            let Some(reply)=target["reply"].as_str() else {return Ok(Vec::new())};
            let mut prompt=Vec::new();
            for pair in array(input,"history")?{
                prompt.push(json!({"role":"user","content":string(pair,"user")?}));
                prompt.push(json!({"role":"assistant","content":string(pair,"assistant")?}));
            }
            prompt.push(json!({"role":"user","content":string(input,"user")?}));
            dialogue(id,family,turn,origin,prompt,reply)
        }
        _=>bail!("unexpected role {role}"),
    };
    Ok(vec![example])
}
