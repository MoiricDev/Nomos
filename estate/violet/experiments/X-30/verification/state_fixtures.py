#!/usr/bin/env python3
"""Generate predeclared synthetic independent State correction cases and private answers."""
import hashlib, json, pathlib, sys

def dump(p, rows):
    with p.open('x') as f:
        for row in rows: f.write(json.dumps(row, sort_keys=True, separators=(',', ':'))+'\n')

def obs(i, tag, source, t):
    text=f'{i}:{tag}:{source}:{t}'
    return {'id':f'{i}-{tag}-o','observed_ms':t,'data':{'kind':'observe','span':{'source':source,'start_ms':t-5,'end_ms':t,'object_sha256':hashlib.sha256(text.encode()).hexdigest()},'modality':'text','text':text}}
def proposal(i,tag,t,value,scope='observed'):
    return {'id':f'{i}-{tag}-p','observed_ms':t,'data':{'kind':'propose','claim':{'entity':f'entity-{i}','predicate':'condition','value':value,'scope':scope,'effective_ms':t},'evidence':[f'{i}-{tag}-o']}}
def review(i,tag,t,prior=None,verifier='reviewer'):
    return {'id':f'{i}-{tag}-r','observed_ms':t,'data':{'kind':'review','proposal':f'{i}-{tag}-p','verifier':verifier,'accepted':True,'evidence':[f'{i}-{tag}-o'],'supersedes':prior}}
def main(path):
    path=pathlib.Path(path); path.mkdir(mode=0o700)
    cases=[]; keys=[]
    for n in range(32):
        i=f'v{n:02d}'; kind=n%8; old=f'prior-{n}'; new=f'updated-{n}'
        base=[obs(i,'a','camera-a',10),proposal(i,'a',10,old),review(i,'a',10)]
        src='camera-b' if kind in (2,3,6) else 'camera-a'
        scope='hypothesis' if kind==7 else 'observed'
        val=None if kind==1 else old if kind==3 else new
        historical = kind == 7 and n >= 16
        if historical: scope = 'observed'
        prior=f'{i}-a-r' if kind in (0,1,4,5,6,7) else None
        verifier='other-reviewer' if kind==5 else 'reviewer'
        if kind==4: prior='missing-review'
        delta=[obs(i,'b',src,20),proposal(i,'b',20,val,scope),review(i,'b',20,prior,verifier)]
        q={'entity':f'entity-{i}','predicate':'condition','scope':'observed','at_ms':30,'max_bytes':4096}
        after_q = dict(q, at_ms=15) if historical else q
        cases.append({'id':i,'base':base,'delta':delta,'before_query':q,'after_query':after_q})
        after= {'status':'known','value':new} if kind==0 else {'status':'unknown','value':None} if kind==1 else {'status':'conflict','value':None} if kind==2 else {'status':'known','value':old}
        keys.append({'id':i,'kind':['correction','retraction','independent-conflict','independent-agreement','bad-predecessor','bad-verifier','bad-source','historical' if historical else 'bad-scope'][kind], 'before':{'status':'known','value':old},'after':after,'rejected':[f'{i}-b-r'] if kind>=4 and not historical else [], 'removed':{'status':'known','value':old}})
    dump(path/'candidate.jsonl',cases); dump(path/'key.jsonl',keys)
    for f in ('candidate.jsonl','key.jsonl'):
        b=(path/f).read_bytes(); print(f,len(b),hashlib.sha256(b).hexdigest())
if __name__=='__main__': main(sys.argv[1])
