#!/usr/bin/env python3
"""Independent X-31 hosted transfer scoring; never changes local decision input."""
import argparse, hashlib, json, re
from collections import Counter
from pathlib import Path
import score

REPORT_MARK='\nReports [id,start_ms,end_ms,modality,text]: '
CLAIM_MARK='\nProvisional claims [entity,predicate,value,scope,effective_ms,report_ids]: '

def parse_prompt(prompt,case):
    dummy={'available_evidence':[],'available_proposals':[]}
    prefix=score.render_prompt(case,dummy)
    if not prompt.startswith(prefix): score.fail('hosted question or instruction differs')
    tail=prompt[len(prefix):];reports=[];proposals=[];decoder=json.JSONDecoder(object_pairs_hook=score.unique)
    if tail.startswith(REPORT_MARK):
        values,end=decoder.raw_decode(tail[len(REPORT_MARK):]);tail=tail[len(REPORT_MARK)+end:]
        if not isinstance(values,list):score.fail('invalid hosted reports')
        for value in values:
            if not isinstance(value,list) or len(value)!=5:score.fail('invalid hosted report')
            alias,start,end,modality,text=value
            if not isinstance(alias,str) or any(r['alias']==alias for r in reports) or type(start)!=int or type(end)!=int or not 0<=start<end<=case['cutoff_ms'] or modality not in ('speech','vision') or not isinstance(text,str) or any(score.span((start,end),w) for w in case['withheld_ms']):score.fail('hosted report boundary invalid')
            reports.append({'alias':alias,'source_id':case['source_id'],'start_ms':start,'end_ms':end,'modality':modality,'text':text})
    if tail.startswith(CLAIM_MARK):
        values,end=decoder.raw_decode(tail[len(CLAIM_MARK):]);tail=tail[len(CLAIM_MARK)+end:];aliases={r['alias'] for r in reports}
        for value in values:
            if not isinstance(value,list) or len(value)!=6:score.fail('invalid hosted claim')
            entity,predicate,val,scope,at,refs=value
            if type(at)!=int or at>case['cutoff_ms'] or not isinstance(refs,list) or not refs or not set(refs)<=aliases:score.fail('hosted claim lacks retained support')
            proposals.append({'claim':dict(zip(('entity','predicate','value','scope','effective_ms'),(entity,predicate,val,scope,at))),'evidence':refs})
    if tail or score.render_prompt(case,{'available_evidence':reports,'available_proposals':proposals})!=prompt:score.fail('hosted prompt is not canonical typed payload')
    return reports,proposals

def material(args):
    roster_sha=score.digest(args.roster)
    if args.mode=='bind':
        cases=score.jsonl(args.roster); key=None
        if len(cases)!=60 or len({x['case_id'] for x in cases})!=60 or any(set(x)!=score.CASE_FIELDS for x in cases):score.fail('invalid answer-free roster')
        for source in score.SOURCES[args.panel]:
            group=[x for x in cases if x['source_id']==source];pairs=Counter(x['pair_id'] for x in group)
            if len(group)!=20 or pairs.pop(None,0)!=12 or sorted(pairs.values())!=[2]*4:score.fail('invalid public transfer roster')
    else:
        cases,key,roster_sha=score.load_roster(args.roster,args.key,args.panel,False)
    source_meta={}
    for source in score.SOURCES[args.panel]:
        source_meta[source]=score.read(Path(args.sources_root)/source/'source.json')
        if key is not None and source_meta[source]!=key['sources'][source]:score.fail('private key source identity differs from staged metadata')
    transfer={x['case_id']:x for x in cases if x['pair_id'] is not None}
    if len(transfer)!=24:score.fail('hosted panel does not contain 24 transfers')
    manifest=score.read(args.manifest);projection=score.jsonl(args.projection);binding=score.read(args.binding)
    required={'panel','manifest_sha256','projection_sha256','judge_sha256','helper_sha256','films'}
    if not required<=set(binding) or binding['helper_sha256']!=score.digest(score.__file__) or binding['panel']!=args.panel or binding['manifest_sha256']!=score.digest(args.manifest) or binding['projection_sha256']!=score.digest(args.projection) or binding['judge_sha256']!=score.digest(__file__):score.fail('hosted input binding differs')
    if manifest['study']!='X-31' or manifest['lane']!=args.panel or manifest['input_kind']!='x31_transfer' or manifest['model']!='gpt-6-luna' or manifest['reasoning_effort']!='low' or manifest['projection_sha256']!=score.digest(args.projection) or manifest['call_count']!=24 or len(manifest['calls'])!=24 or len(projection)!=24:score.fail('invalid hosted panel manifest')
    if {x['id'] for x in projection}!=set(transfer) or len({x['id'] for x in projection})!=24:score.fail('hosted case IDs differ from frozen transfers')
    films={x['source_id']:x for x in binding['films']}
    if len(films)!=3 or set(films)!=set(score.SOURCES[args.panel]):score.fail('hosted film roster mismatch')
    early={}
    for source,entry in films.items():
        if not {'source_id','official_video_id','luna_path','luna_sha256','receipt_path','receipt_sha256','local_requests_sha256'}<=set(entry):score.fail('invalid film binding')
        if entry['official_video_id']!=source_meta[source]['id']:score.fail('video ID differs from private source identity')
        lp=Path(entry['luna_path']);rp=Path(entry['receipt_path'])
        if score.digest(lp)!=entry['luna_sha256'] or score.digest(rp)!=entry['receipt_sha256']:score.fail('film packet digest differs')
        receipt=score.read(rp)
        if receipt['source_id']!=source or receipt['source_sha256']!=source_meta[source]['media_sha256'] or receipt['roster_sha256']!=roster_sha:score.fail('film source receipt mismatch')
        listed=receipt.get('luna_sha256',receipt.get('artifacts',{}).get('luna.jsonl'))
        if listed!=score.digest(lp):score.fail('film receipt does not bind packet')
        requests=receipt.get('prescribed_full_qwen_requests_sha256',receipt.get('artifacts',{}).get('model-requests.json'))
        if requests!=entry['local_requests_sha256']:score.fail('film full request binding differs')
        rows=score.jsonl(lp)
        if len(rows)!=8 or any(set(x)!={'id','source_id','prompt'} or x['source_id']!=source for x in rows):score.fail('film packet shape mismatch')
        for row in rows:
            if row['id'] in early:score.fail('duplicate film case')
            early[row['id']]=row
    local={}
    for path in args.local_terminal:
        terminal=score.read(path);root=Path(path).parent
        if terminal['attempt']!=root.name or terminal['command_exit']!=0:score.fail('local comparison not closed')
        comp=root/'evidence/comparison'; receipt=score.read(comp/'receipt.json')
        for n in ('receipt.json','primary.jsonl','luna.jsonl'):
            f=comp/n
            if terminal['files'].get(f'evidence/comparison/{n}',{}).get('sha256')!=score.digest(f):score.fail('local case terminal hash mismatch')
        if receipt['roster_sha256']!=roster_sha or any(receipt['artifacts'][n]!=score.digest(comp/n) for n in ('primary.jsonl','luna.jsonl')):score.fail('local case receipt mismatch')
        source=receipt['source_id']
        if source not in films or receipt['source_sha256']!=source_meta[source]['media_sha256']:score.fail('local source mismatch')
        for row in score.jsonl(comp/'primary.jsonl'):
            if row['arm']=='typed' and row['case_id'] in transfer:
                if row['case_id'] in local:score.fail('local film supplied twice')
                local[row['case_id']]=row
    byid={x['id']:x for x in projection}; calls={x['input_id']:x for x in manifest['calls']}
    if set(calls)!=set(transfer) or len({x['call_id'] for x in manifest['calls']})!=24:score.fail('hosted call mapping invalid')
    materialized=[]
    for cid,c in transfer.items():
        row=byid[cid];call=calls[cid];source=c['source_id'];packet=early[cid]
        if set(row)!={'id','source_id','prompt'} or row['source_id']!=films[source]['official_video_id'] or row['prompt']!=packet['prompt'] or call['prompt_sha256']!=hashlib.sha256(row['prompt'].encode()).hexdigest():score.fail('hosted prompt differs from frozen source packet')
        reports,proposals=parse_prompt(row['prompt'],c)
        if cid in local:
            l=local[cid]
            if l['source_id']!=source or l['prompt']!=row['prompt'] or l['available_evidence']!=reports or [{'claim':x['claim'],'evidence':x['evidence']} for x in l['available_proposals']]!=proposals:score.fail('hosted and local typed payload differ')
        materialized.append({'case':c,'call':call,'projection':row,'reports':reports,'proposals':proposals,'local_match':cid in local})
    return materialized,key,{'panel':args.panel,'manifest_sha256':score.digest(args.manifest),'projection_sha256':score.digest(args.projection),'input_binding_sha256':score.digest(args.binding),'judge_sha256':score.digest(__file__),'helper_sha256':score.digest(score.__file__),'roster_sha256':roster_sha,'local_terminal_sha256':[score.digest(x) for x in args.local_terminal]}

def calls(archive,manifest,mat):
    journal=score.jsonl(archive/'reservations.jsonl') if (archive/'reservations.jsonl').exists() else []
    if not (archive/'manifest-copy.json').exists() or score.digest(archive/'manifest-copy.json')!=score.digest(manifest):score.fail('hosted archive manifest differs')
    output={}
    for x in mat:
        call=x['call'];cid=call['call_id'];records=[r for r in journal if r.get('call_id')==cid];reserved=[r for r in records if r.get('event')=='reserved'];started=[r for r in records if r.get('event')=='attempt_started'];finished=[r for r in records if r.get('event')=='attempt_finished']
        if len(reserved)!=1 or len(started)>1 or len(finished)>1 or reserved[0]['input_id']!=call['input_id'] or reserved[0]['prompt_sha256']!=call['prompt_sha256'] or reserved[0]['manifest_sha256']!=score.digest(manifest):score.fail('invalid hosted reservation')
        directory=archive/'calls'/cid;result=directory/'result.json'
        if not result.exists():output[cid]={'status':'missing','answer':None,'citations':[]};continue
        if len(started)!=1 or len(finished)!=1 or score.digest(result)!=finished[0]['receipt_sha256']:score.fail('hosted result not sealed by reservation journal')
        r=score.read(result);prompt=directory/'prompt.txt';response=directory/'response.txt';events=directory/'events.jsonl'
        raw=response.read_bytes() if response.exists() else b''
        rowhash=hashlib.sha256((json.dumps(x['projection'],sort_keys=True,separators=(',',':'),ensure_ascii=False)+'\n').encode()).hexdigest()
        if (r['input_sha256']!=rowhash or r['model_selector']!='gpt-6-luna' or r['reasoning_effort']!='low' or finished[0]['response_sha256']!=r['response_sha256'] or r['call_id']!=cid or r['input_id']!=call['input_id'] or r['manifest_sha256']!=score.digest(manifest) or r['projection_sha256']!=score.digest(Path(score.read(manifest)['projection_path'])) or r['prompt_sha256']!=call['prompt_sha256'] or not prompt.exists() or score.digest(prompt)!=call['prompt_sha256'] or hashlib.sha256(raw).hexdigest()!=r['response_sha256'] or raw.decode('utf8',errors='replace')!=r['delivered_raw_text']):score.fail('hosted result identity mismatch')
        parsed=score.jsonl(events) if events.exists() else []
        quota=any('quota' in json.dumps(e).lower() or 'usage limit' in json.dumps(e).lower() for e in parsed)
        if quota!=r['events']['quota_response_detected']:score.fail('hosted quota receipt mismatch')
        if quota:output[cid]={'status':'quota','answer':None,'citations':[]};continue
        if r['status']!='delivered':output[cid]={'status':'invalid','answer':None,'citations':[]};continue
        final=[e.get('item',{}).get('text') for e in parsed if e.get('type')=='item.completed' and e.get('item',{}).get('type')=='agent_message']
        if r['exit_code']!=0 or r['timed_out'] or not r['response_within_limit'] or not r['raw_output_matches_event'] or len(final)!=1 or final[0].encode()!=raw or sum(e.get('type')=='turn.completed' for e in parsed)!=1:score.fail('delivered hosted event evidence invalid')
        try:
            data=score.model_json(raw.decode('utf8'));answer=data['answer'];ids=data['citations']
            if set(data)!={'answer','citations'} or (answer is not None and (not isinstance(answer,str) or not 1<=len(answer.strip())<=500)) or not isinstance(ids,list) or len(ids)>8 or len(ids)!=len(set(ids)) or any(not isinstance(i,str) for i in ids):raise ValueError()
        except (ValueError,KeyError,TypeError,UnicodeDecodeError):output[cid]={'status':'invalid','answer':None,'citations':[]};continue
        evidence={z['alias']:z for z in x['reports']}
        if any(i not in evidence for i in ids):output[cid]={'status':'invalid','answer':None,'citations':[]};continue
        if answer is None or score.normalized(answer) in {'unknown','insufficient evidence','not enough information','cannot determine'}:
            output[cid]={'status':'abstained' if not ids else 'invalid','answer':None,'citations':[]};continue
        output[cid]={'status':'answered','answer':answer.strip(),'citations':[evidence[i] for i in ids]}
    return output

def run(args):
    mat,key,bind=material(args)
    if args.mode=='bind':
        score.write(args.output,{'binding':bind,'enrolled':len(mat),'per_source':dict(Counter(x['case']['source_id'] for x in mat)),'local_typed_matches':sum(x['local_match'] for x in mat),'case_ids':[x['case']['case_id'] for x in mat]});return
    archive=Path(args.archive);results=calls(archive,Path(args.manifest),mat);queue=[];items=[]
    for x in mat:
        c=x['case'];res=results[x['call']['call_id']];expected=key['entries'][c['case_id']]
        exact=res['status']=='answered' and any(score.normalized(res['answer'])==score.normalized(a) for a in expected['accepted'])
        localized=bool(res['citations']) and all(any(score.span((i['start_ms'],i['end_ms']),s) for s in expected['supporting_ms']) for i in res['citations'])
        rid=c['case_id'];items.append({'case_id':rid,'source_id':c['source_id'],'pair_id':c['pair_id'],'status':res['status'],'answer_exact':bool(exact),'localized':localized,'local_typed_match':x['local_match']})
        if exact and localized:queue.append({'id':rid,'question':c['prompt'],'answer':res['answer'],'citations':res['citations'],'supporting_ms':expected['supporting_ms'],'available_evidence':x['reports'],'available_proposals':x['proposals']})
    bind['archive_manifest_sha256']=score.digest(archive/'manifest-copy.json');bind['reservation_sha256']=score.digest(archive/'reservations.jsonl');bind['result_sha256']={x['call']['call_id']:score.digest(archive/'calls'/x['call']['call_id']/'result.json') for x in mat if (archive/'calls'/x['call']['call_id']/'result.json').exists()}
    if args.mode=='prepare':score.write(args.output,{'binding':bind,'review_queue':queue,'items':items});return
    review=score.read(args.review)
    if set(review)!={'binding','decisions'} or review['binding']!=bind or not set(review['decisions'])<={q['id'] for q in queue}:score.fail('hosted review does not bind this frozen result')
    pending=[];counts=Counter();pairs={}
    for item in items:
        counts['enrolled']+=1;counts['status_'+item['status']]+=1;counts['answer_exact']+=item['answer_exact'];counts['localized']+=item['localized']
        possible=item['answer_exact'] and item['localized'];dec=review['decisions'].get(item['case_id'])
        if possible and dec is None:pending.append(item['case_id'])
        if dec is not None and (set(dec)!={'source_entails','retained_report_entails','reason'} or type(dec['source_entails'])!=bool or type(dec['retained_report_entails'])!=bool or not isinstance(dec['reason'],str) or not dec['reason'].strip()):score.fail('invalid hosted review')
        grounded=bool(possible and dec and dec['source_entails'] and dec['retained_report_entails']);counts['grounded']+=grounded;pairs.setdefault(item['pair_id'],[]).append(grounded);item['grounded']=grounded
    counts['transfer_pairs']=len(pairs);counts['transfer_pairs_both_grounded']=sum(len(v)==2 and all(v) for v in pairs.values())
    score.write(args.output,{'binding':bind,'review_sha256':score.digest(args.review),'counts':dict(counts),'pending_review':pending,'items':items,'promotion_gate':'excluded'})

def main():
    p=argparse.ArgumentParser();p.add_argument('mode',choices=('bind','prepare','score'));p.add_argument('--panel',choices=tuple(score.SOURCES),required=True)
    for x in ('roster','manifest','projection','binding','output'):p.add_argument('--'+x,required=True)
    p.add_argument('--key');p.add_argument('--sources-root',default='/data/violet/x31-runs/sources')
    p.add_argument('--archive');p.add_argument('--local-terminal',action='append',default=[]);p.add_argument('--review')
    a=p.parse_args()
    if a.mode in ('prepare','score') and (not a.archive or not a.key):score.fail('prepare and score require an archive and private key')
    if a.mode=='score' and not a.review:score.fail('score requires a review')
    run(a)
if __name__=='__main__':
    try:main()
    except (ValueError,KeyError,TypeError,OSError) as e:raise SystemExit(str(e))
