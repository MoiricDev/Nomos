#!/usr/bin/python3
"""Stage pinned Exercism examples as operator-gap tasks and replay native tests.

This is an orchestration wrapper around the same bubblewrap, timeout and Fedora
worker primitives as the qualified HumanEval native grader. No network access.
"""
import argparse
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import tomllib

REV = '0a9b22d667da5a226bf480b0152ae29dfba99545'
SALT = 'violet-wsp-exercism-v1:'
PAIRS = (['+', '-'], ['==', '!='])
ROOT = Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location('native', ROOT / 'composite/transfer/humaneval.py')
native = importlib.util.module_from_spec(spec)
spec.loader.exec_module(native)

def digest(b): return hashlib.sha256(b).hexdigest()
def write_jsonl(path, rows): path.write_text(''.join(json.dumps(r, sort_keys=True, ensure_ascii=False)+'\n' for r in rows))
def read_jsonl(path): return [json.loads(x) for x in path.read_text().splitlines()]
def norm(s): return re.sub(r'\s+', '', s)

# Ignore comments, ordinary/raw string literals, and character literals while scanning.
TOKEN = re.compile(r'//[^\n]*|/\*[\s\S]*?\*/|(?:br|r)(?P<h>\#*)"[\s\S]*?"(?P=h)|b?"(?:\\.|[^"\\])*"|b?\'(?:\\.|[^\'\\])\'|==|!=|(?<![+\-<>=!])(?:\+|-)(?![+\->=])', re.M)
def positions(source):
    out=[]
    for m in TOKEN.finditer(source):
        op=m.group()
        if op not in ('+', '-', '==', '!='): continue
        # Binary operators separated by whitespace keep the extraction unambiguous.
        if m.start()==0 or m.end()==len(source) or not source[m.start()-1].isspace() or not source[m.end()].isspace(): continue
        out.append((m.start(),op))
    return out

def run_case(source, tests, crate, toolchain, scratch, tag):
    work=scratch/tag; work.mkdir()
    (work/'lib.rs').write_text(source)
    (work/'test.rs').write_text(tests)
    mounts=((work,'/work',True),)
    box=native.sandbox(toolchain,mounts)+['--chdir','/work']
    rustc='/toolchain/bin/rustc'
    lib=box+[rustc,'--edition=2024','--crate-name',crate,'--crate-type=rlib','lib.rs','-o','libexercise.rlib']
    if native.run(lib, work/'lib.log', 25): return 'compile_error'
    test=box+[rustc,'--edition=2024','--test','test.rs','--extern',f'{crate}=/work/libexercise.rlib','-o','test-bin']
    if native.run(test, work/'build.log', 25): return 'compile_error'
    binary=work/'test-bin'
    boxrun=native.sandbox(mounts=((binary,'/native-test',False),))
    if native.run(boxrun+['/native-test','--list'],work/'list.log',5): return 'runtime_error'
    entries=re.findall(r'^.+: test$',(work/'list.log').read_text(),re.M)
    if not entries: return 'no_tests'
    code=native.run(boxrun+['/native-test','--include-ignored','--test-threads=1'],work/'run.log',10)
    output=(work/'run.log').read_text(errors='replace')
    if code==0 and re.search(r'test result: ok\. [1-9][0-9]* passed;', output): return 'pass'
    if code==101 and re.search(r'test result: FAILED\..* [1-9][0-9]* failed;', output): return 'test_failure'
    return 'runtime_timeout' if code==124 else 'runtime_error'

def stage(args):
    native.worker_required()
    rev=subprocess.check_output(['git','-C',str(args.upstream),'rev-parse','HEAD'], text=True).strip()
    if rev != REV: raise ValueError('unexpected upstream commit')
    # Avoid dependence on mutable upstream files.
    if subprocess.check_output(['git','-C',str(args.upstream),'status','--porcelain'],text=True).strip(): raise ValueError('dirty upstream')
    if args.output.exists(): raise ValueError('output exists')
    args.output.mkdir(parents=True); (args.output/'grader').mkdir()
    previous=read_jsonl(args.previous)
    # Prior calibration and heldout full canonical functions: normalize whitespace.
    prior={norm(x['case']['task']['prefix']+x['case']['task']['reference']) for x in previous}
    # calibration key lives in a separate file if available.
    if args.calibration_key:
        prior.update(norm(x['prefix']+x['target']+x['suffix']) for x in read_jsonl(args.calibration_key))
    exercises=list((args.upstream/'exercises/practice').iterdir())
    exercises.sort(key=lambda p:(digest((SALT+p.name).encode()),p.name))
    held=[]; keys=[]; audit=[]
    with tempfile.TemporaryDirectory(prefix='exercism-stage-',dir=args.output) as tmp:
      scratch=Path(tmp)
      for p in exercises:
        if len(held)>=30: break
        example=p/'.meta/example.rs'; cargo=p/'Cargo.toml'; tests=list((p/'tests').glob('*.rs')) if (p/'tests').is_dir() else []
        if not example.is_file() or not cargo.is_file() or len(tests)!=1: continue
        cfg=tomllib.loads(cargo.read_text()); deps=cfg.get('dependencies',{}); dev=cfg.get('dev-dependencies',{})
        if deps or dev or cfg.get('build-dependencies',{}): continue
        src=example.read_text(); ts=tests[0].read_text(); ops=positions(src)
        if not ops: continue
        if norm(src) in prior: audit.append({'slug':p.name,'reason':'normalized_full_source_overlap'}); continue
        # Fixed position chosen before testing, not conditioned on test outcomes.
        pos,op=min(ops,key=lambda x:(digest((SALT+p.name+':'+str(x[0])).encode()),x[0]))
        pair=next(pair for pair in PAIRS if op in pair); alt=next(x for x in pair if x!=op)
        crate=cfg['package']['name'].replace('-','_')
        i=len(audit)
        c=run_case(src,ts,crate,args.toolchain,scratch,f'{i}-canonical')
        a=run_case(src[:pos]+alt+src[pos+len(op):],ts,crate,args.toolchain,scratch,f'{i}-alternate') if c=='pass' else 'not_run'
        audit.append({'slug':p.name,'canonical':c,'alternate':a})
        if c!='pass' or a!='test_failure': continue
        case_id='exercism-'+p.name
        held.append({'id':case_id,'prefix':src[:pos],'suffix':src[pos+len(op):],'choices':pair})
        keys.append({'id':case_id,'target':op,'crate':crate,'tests':ts,'upstream_example_sha256':digest(src.encode()),'upstream_tests_sha256':digest(ts.encode()),'upstream_tests_path':str(tests[0].relative_to(args.upstream))})
        print(f'accepted {len(held)} {case_id}',flush=True)
    write_jsonl(args.output/'heldout.jsonl',held); write_jsonl(args.output/'grader/key.jsonl',keys)
    (args.output/'grader/audit.json').write_text(json.dumps({'revision':REV,'salt':SALT,'prior_normalized_sources':len(prior),'candidates':audit},indent=2)+'\n')
    (args.output/'manifest.json').write_text(json.dumps({'upstream_commit':REV,'heldout_sha256':digest((args.output/'heldout.jsonl').read_bytes()),'key_sha256':digest((args.output/'grader/key.jsonl').read_bytes()),'n':len(held)},indent=2)+'\n')
    if not held: raise ValueError('no usable fixtures')

def main():
    p=argparse.ArgumentParser(); p.add_argument('--upstream',type=Path,required=True); p.add_argument('--output',type=Path,required=True); p.add_argument('--toolchain',type=Path,required=True); p.add_argument('--previous',type=Path,required=True); p.add_argument('--calibration-key',type=Path)
    stage(p.parse_args())
if __name__=='__main__': main()
