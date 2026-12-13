"""Custody-only CoGenT sampling with exact public CLEVR program interventions."""
import argparse
from collections import Counter, defaultdict, deque
from dataclasses import dataclass
from functools import lru_cache
import hashlib
import hmac
import importlib.util
import json
import os
from pathlib import Path
from zipfile import ZipFile

META_SHA = "1b3a7de7624e4204cea9eb91c9125ebcebea8e92a9088606f6114ab39cedb9e5"
IMAGE_SHA = "f4aae453dceb4a190948948c45173d7f7c328fcd4e19c83297e08823164b90c3"
ENGINE_SHA = "b4b4d4e38d5c57470271b095cb5087af41b234efc8fb6103d898724b9081b4c2"
A_CUBES = ("gray", "blue", "brown", "yellow")
A_CYLINDERS = ("red", "green", "purple", "cyan")
PALETTES = {"A":{"cube":A_CUBES, "cylinder":A_CYLINDERS},
            "B":{"cube":A_CYLINDERS, "cylinder":A_CUBES}}
LIMITS = {"cube":12, "cylinder":12, "sphere":8}


def canon(obj):
    return json.dumps(obj, sort_keys=True, separators=(",",":"), ensure_ascii=False).encode()


def sha(data):
    return hashlib.sha256(data).hexdigest()


def file_hash(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f,"sha256").hexdigest()


def priority(secret, domain, identity):
    return hmac.digest(secret, domain.encode()+b"\0"+canon(identity),"sha256")


def write_json(path, obj):
    with path.open("xb") as f:
        f.write(canon(obj)+b"\n")


def engine_from(path):
    if file_hash(path)!=ENGINE_SHA:
        raise ValueError("incorrect official engine")
    spec=importlib.util.spec_from_file_location("pinned_clevr",path)
    mod=importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def plan(program, engine):
    """Return a validated native program, its reachable canonical DAG and output domain."""
    nodes=[]
    for i,n in enumerate(program):
        op, inputs=n["function"], n["inputs"]
        if op not in engine.execute_handlers or any(type(j) is not int or not 0<=j<i for j in inputs):
            raise ValueError("unsupported_or_noncausal_program")
        nodes.append({"type":op,"inputs":inputs,"side_inputs":n.get("value_inputs",[])})
    term=nodes[-1]["type"]
    if term=="count":
        domain="integer"
    elif term in {"exist","less_than","greater_than"} or term.startswith("equal_"):
        domain="boolean"
    elif term in {"query_color","query_shape","query_material","query_size"}:
        domain=term.removeprefix("query_")
    else:
        raise ValueError("unsupported_output_domain")
    visited={}
    dag=[]
    def visit(i):
        if i not in visited:
            edges=[visit(j) for j in nodes[i]["inputs"]]
            visited[i]=len(dag)
            dag.append([nodes[i]["type"],edges])
        return visited[i]
    visit(len(nodes)-1)
    return {"nodes":nodes},dag,domain


def answer(engine,question,scene):
    result=engine.answer_question(question,None,scene,cache_outputs=False)
    if result=="__INVALID__":
        return None
    if type(result) is bool:
        return "yes" if result else "no"
    if type(result) in (str,int):
        return str(result)
    raise ValueError("unsupported_answer")


class Variants:
    """Cache immutable attribute variants, including isolated official same-attribute caches."""
    def __init__(self, split, raw):
        self.original={k:v for k,v in raw.items() if not k.startswith("_same_")}
        self.changes=[]
        pal=PALETTES[split]
        for i,obj in enumerate(self.original["objects"]):
            color,shape=obj["color"],obj["shape"]
            palette=A_CUBES+A_CYLINDERS if shape=="sphere" else pal[shape]
            if color not in palette:
                raise ValueError("source_palette_violation")
            if shape=="sphere":
                shapes=[s for s,colors in pal.items() if color in colors]
            else:
                shapes=["sphere"]
            variants={}
            for attr,values in [("color",[c for c in palette if c!=color]),("shape",shapes)]:
                variants[attr]=[]
                for value in values:
                    objs=list(self.original["objects"])
                    objs[i]={**obj,attr:value}
                    # Create before the original has any populated official same-attribute caches.
                    changed={**self.original,"objects":objs}
                    variants[attr].append((value,changed))
            self.changes.append(variants)


def eligibility(engine, native, dag, original_answer, contexts):
    original=answer(engine,native,contexts.original)
    if original is None or original!=original_answer:
        return "invalid_or_source_disagreement",None
    ops={op for op,_ in dag}
    if not all(ops.intersection({"filter_"+a,"query_"+a,"same_"+a}) for a in ("color","shape")):
        return "no_color_and_shape_dependency",None
    evaluations={}
    def outcome(index,attr,value,scene):
        key=(index,attr,value)
        if key not in evaluations:
            evaluations[key]=answer(engine,native,scene)
        return evaluations[key]
    def witness(i,attr):
        for v,s in contexts.changes[i][attr]:
            changed=outcome(i,attr,v,s)
            if changed is not None and changed!=original:
                return {"value":v,"answer":changed}
        return None
    focal=None
    for i,variants in enumerate(contexts.changes):
        shape_change=witness(i,"shape")
        if shape_change is None:
            continue
        color_change=witness(i,"color")
        if color_change is None:
            continue
        if focal is not None:
            return "multiple_focal_objects",None
        focal={"index":i,"shape":contexts.original["objects"][i]["shape"],
               "color_witness":color_change,"shape_witness":shape_change}
    if focal is None:
        return "no_unique_dual_witness",None
    if focal["shape"]=="sphere":
        for i,obj in enumerate(contexts.original["objects"]):
            if obj["shape"]!="sphere":
                for attr,vs in contexts.changes[i].items():
                    if any(outcome(i,attr,v,s)!=original for v,s in vs):
                        return "sphere_control_changed_or_undefined",None
    return "eligible",focal


@dataclass
class Case:
    split:str
    image:int
    question:int
    file:str
    text:str
    answer:str
    family:int
    domain:str
    skeleton:str
    focus:dict
    parent:str
    render:str
    @property
    def source(self):
        return [self.split,self.image,self.question]
    @property
    def key(self):
        return (self.family,self.domain,self.skeleton)


def census(meta,engine,retired):
    frame=[]
    counts=Counter()
    retired_ims=retired["images"]
    retired_family=set(retired["question_families"])
    retired_skeleton=set(retired["skeleton_sha256"])
    parents=retired["parent_by_image"]
    retired_parents=set(retired["retired_parents"])
    retired_renders=set()
    folds={}
    for split in ("A","B"):
        base=f"CLEVR_CoGenT_v1.0/"
        scenes=json.loads(meta.read(base+f"scenes/CLEVR_val{split}_scenes.json"))["scenes"]
        by_id={s["image_index"]:s for s in scenes}
        render_hash={i:sha(canon([s["objects"],s["relationships"],s.get("directions")])) for i,s in by_id.items()}
        for i in retired_ims[split]:
            if i not in by_id:
                raise ValueError("unknown retired image index")
            retired_renders.add(render_hash[i])
            explicit=parents.get(f"{split}:{i}")
            if explicit is not None:
                retired_parents.add(explicit)
        folds[split]=(by_id,render_hash)
    for split,(scenes,renders) in folds.items():
        questions=json.loads(meta.read(f"CLEVR_CoGenT_v1.0/questions/CLEVR_val{split}_questions.json"))["questions"]
        by_image=defaultdict(list)
        for q in questions:
            by_image[q["image_index"]].append(q)
        for image,qs in by_image.items():
            parent=parents.get(f"{split}:{image}",f"{split}:{image}")
            if image in retired_ims[split] or parent in retired_parents or renders[image] in retired_renders:
                counts[split,"retired_image_or_copy"]+=len(qs)
                continue
            ctx=Variants(split,scenes[image])
            for q in qs:
                family=q.get("question_family_index")
                if type(family) is not int:
                    counts[split,"missing_question_family"]+=1
                    continue
                if family in retired_family:
                    counts[split,"retired_family"]+=1
                    continue
                try:
                    native,dag,domain=plan(q["program"],engine)
                except (IndexError,KeyError,ValueError):
                    counts[split,"unsupported_program"]+=1
                    continue
                skel=sha(canon(dag))
                if skel in retired_skeleton:
                    counts[split,"retired_skeleton"]+=1
                    continue
                reason,focus=eligibility(engine,native,dag,q["answer"],ctx)
                counts[split,reason]+=1
                if focus:
                    frame.append(Case(split,image,q["question_index"],q["image_filename"],
                        q["question"],q["answer"],family,domain,skel,focus,parent,renders[image]))
    return frame,counts


def choose(frame,key,asset_id,banned_pixels):
    by_shape=defaultdict(lambda:defaultdict(lambda:{"A":[],"B":[]}))
    for q in frame:
        by_shape[q.focus["shape"]][q.key][q.split].append(q)
    order={}
    totals={}
    for shape in LIMITS:
        order[shape]=deque(sorted(by_shape[shape],key=lambda k:(priority(key,"match-key",[shape,k]),k)))
        for match,split in by_shape[shape].items():
            for s,items in split.items():
                items.sort(key=lambda q:(priority(key,"record",q.source),q.source))
            totals[shape,match]=[len(split["A"]),len(split["B"])]
    used=set()
    blocks=[]
    per_shape=Counter()
    def tags(q):
        return {("scene",q.split,q.image),("parent",q.parent),("render",q.render),("pixels",asset_id(q))}
    def take(items,needed,provisional):
        selected=[]
        for q in items:
            if asset_id(q) in banned_pixels:
                continue
            t=tags(q)
            if used.isdisjoint(t) and provisional.isdisjoint(t):
                provisional.update(t)
                selected.append(q)
                if len(selected)==needed:
                    break
        return selected
    while True:
        progress=False
        for shape,limit in LIMITS.items():
            if per_shape[shape]>=limit:
                continue
            queue=order[shape]
            for _ in range(len(queue)):
                match=queue.popleft()
                parts=by_shape[shape][match]
                # The precommitted within-key A-then-B order is deterministic.
                local=set()
                a,b=[],[]
                if len(parts["B"])>=2:
                    for aq in parts["A"]:
                        local=set()
                        a=take([aq],1,local)
                        if a:
                            b=take(parts["B"],2,local)
                            if len(b)==2:
                                break
                if len(b)==2:
                    blocks.append((shape,match,a+b))
                    used.update(local)
                    per_shape[shape]+=1
                    queue.append(match)
                    progress=True
                    break
                # Used assets only grow; this deterministic key has exhausted its available rows.
        if not progress:
            return blocks,totals


def components(rows):
    parent=list(range(len(rows)))
    def find(i):
        while i!=parent[i]:
            parent[i]=parent[parent[i]]
            i=parent[i]
        return i
    tags={}
    for i,(q,pixels) in enumerate(rows):
        for tag in [("family",q.family),("dag",q.skeleton),("parent",q.parent),("render",q.render),("pixels",pixels)]:
            if tag in tags:
                parent[find(i)]=find(tags[tag])
            else:
                tags[tag]=i
    return [find(i) for i in range(len(rows))]


def publish(out, key, blocks, totals, counts, frame, png, retired_hash):
    private=out/"private"
    legal=out/"legal"
    private.mkdir()
    legal.mkdir()
    (legal/"png").mkdir()
    roster=[]
    projection=[]
    pixels={}
    for j,(shape,match,selected) in enumerate(blocks):
        for q in selected:
            alias=priority(key,"public-alias",q.source).hex()
            name=alias+".png"
            raw=png(q)
            pixel_hash=sha(raw)
            pixels[(q.split,q.image)]=pixel_hash
            with (legal/"png"/name).open("xb") as f:
                f.write(raw)
            projection.append({"id":alias,"question":q.text,"image":"png/"+name,"image_sha256":pixel_hash})
            roster.append({"id":alias,"block":j,"case":vars(q),"image_sha256":pixel_hash})
    projection.sort(key=lambda r:r["id"])
    with (legal/"projection.jsonl").open("xb") as f:
        for row in projection:
            f.write(canon(row)+b"\n")
    write_json(private/"answers-roots.json",roster)
    write_json(private/"eligibility-by-key.json",[
        {"shape":shape,"match":match,"A":nums[0],"B":nums[1],"count_ceiling":min(nums[0],nums[1]//2)}
        for (shape,match),nums in sorted(totals.items())])
    with (private/"eligible-census.jsonl").open("xb") as f:
        for q in frame:
            f.write(canon(vars(q))+b"\n")
    nblocks=Counter(shape for shape,_,_ in blocks)
    diagnostics={}
    for cond in ("all_B","shift_sensitive_B"):
        cases=[q for shape,_,sel in blocks for q in sel
               if q.split=="B" and (cond=="all_B" or shape!="sphere")]
        labs=components([(q,pixels[q.split,q.image]) for q in cases])
        sizes=sorted(Counter(labs).values(),reverse=True)
        diagnostics[cond]={"roots":len(cases),"known_dependency_components":len(sizes),
            "component_sizes":sizes,"family_count":len({q.family for q in cases}),
            "skeleton_count":len({q.skeleton for q in cases}),
            "best_case_unanimous_one_sided_sign_p_if_independent":2.0**(-len(sizes))}
        write_json(private/(cond+".json"),[
            {"id":priority(key,"public-alias",q.source).hex(),"component":cl} for q,cl in zip(cases,labs)])
    summary={"metadata_sha256":META_SHA,"archive_sha256":IMAGE_SHA,"engine_sha256":ENGINE_SHA,
        "key_commitment_sha256":sha(key),"retired_sha256":retired_hash,
        "selector_sha256":file_hash(Path(__file__)),
        "frame_exclusion_counts":{a:{reason:n for (s,reason),n in sorted(counts.items()) if s==a} for a in ("A","B")},
        "eligible_by_shape":{s:{f:sum(q.focus["shape"]==f and q.split==s for q in frame) for f in LIMITS} for s in ("A","B")},
        "matched_blocks":{s:nblocks[s] for s in LIMITS},"quota_complete":all(nblocks[s]==n for s,n in LIMITS.items()),
        "diagnostics":diagnostics,"projection_sha256":file_hash(legal/"projection.jsonl"),
        "private_roster_sha256":file_hash(private/"answers-roots.json"),
        "eligibility_by_key_sha256":file_hash(private/"eligibility-by-key.json"),
        "eligible_census_sha256":file_hash(private/"eligible-census.jsonl"),
        "inference":"Requires independent generating-lineage and qualified-arm admission by custody."}
    write_json(out/"summary.json",summary)
    return summary


def main():
    ap=argparse.ArgumentParser(description=__doc__)
    for name in ("key","metadata","images","engine","retired","output-new"):
        ap.add_argument("--"+name,type=Path,required=True)
    args=ap.parse_args()
    os.umask(0o077)
    key=args.key.read_bytes()
    if len(key)<32 or file_hash(args.metadata)!=META_SHA or file_hash(args.images)!=IMAGE_SHA:
        raise ValueError("key size or dataset identity mismatch")
    engine=engine_from(args.engine)
    retired=json.loads(args.retired.read_bytes())
    out=args.output_new
    out.mkdir(exist_ok=False)
    with ZipFile(args.metadata) as meta, ZipFile(args.images) as images:
        @lru_cache(maxsize=None)
        def pixel_hash(split,filename):
            return sha(images.read(f"CLEVR_CoGenT_v1.0/images/val{split}/{filename}"))
        def png(q):
            return images.read(f"CLEVR_CoGenT_v1.0/images/val{q.split}/{q.file}")
        frame,counts=census(meta,engine,retired)
        retired_pixels=set()
        for split,ids in retired["images"].items():
            for i in ids:
                name=f"CLEVR_val{split}_{i:06d}.png"
                retired_pixels.add(pixel_hash(split,name))
        blocks,totals=choose(frame,key,lambda q:pixel_hash(q.split,q.file),retired_pixels)
        summary=publish(out,key,blocks,totals,counts,frame,png,file_hash(args.retired))
    print(json.dumps({"summary_sha256":file_hash(out/"summary.json"),"matched_blocks":summary["matched_blocks"],
                      "component_counts":{k:v["known_dependency_components"] for k,v in summary["diagnostics"].items()}}))


if __name__=="__main__":
    main()
