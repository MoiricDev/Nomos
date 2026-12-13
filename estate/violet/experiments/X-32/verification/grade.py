#!/usr/bin/env python3
"""Independently grade one frozen Rust candidate using the bounded native runner."""
import argparse, hashlib, json, pathlib, subprocess, sys, tempfile

ROOT = pathlib.Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / 'experiments/local-benchmarks'))
import run as offline

def sha(b): return hashlib.sha256(b).hexdigest()

def main():
    p=argparse.ArgumentParser()
    for n in ('sealed','case-id','held','output'): p.add_argument('--'+n,required=True)
    p.add_argument('--held-sha256'); a=p.parse_args(); candidate_bytes=pathlib.Path(a.sealed).read_bytes(); candidate=json.loads(candidate_bytes)
    held_bytes=pathlib.Path(a.held).read_bytes()
    if a.held_sha256 and sha(held_bytes)!=a.held_sha256: raise ValueError('held commitment mismatch')
    keys=json.loads(held_bytes); key=keys['cases'][a.case_id]
    if set(candidate)!={'id','kind','source'} or candidate['id']!=a.case_id or candidate['kind']!=key['kind'] or not isinstance(candidate['source'],str): raise ValueError('candidate identity/schema mismatch')
    src=candidate['source']; out=pathlib.Path(a.output); out.mkdir(mode=0o700)
    verdict='fail'; reason=''; compiled=False; phase='setup'
    if key['kind']=='function':
        if not key['tests'].startswith('}\n\nfn main() {\n'):
            reason='test framing mismatch'
            source=None
        else:
            witness='violet-x32-tests-'+sha(key['tests'].encode())[:24]
            tests=key['tests'].replace('}\n\nfn main() {\n','\n\nfn violet_multipl_e_checks() {\n',1)
            source=(src+'\n'+tests+'\nfn main() { violet_multipl_e_checks(); println!("'+witness+'"); }\n').encode()
    elif key['kind']=='program': source=src.encode()
    else: raise ValueError('invalid held kind')
    if source is not None:
        try:
            with tempfile.TemporaryDirectory(prefix='native-grade-', dir=pathlib.Path(a.held).parent) as raw:
                scratch=pathlib.Path(raw)
                srcpath=scratch/'candidate.rs'; offline.write_new(srcpath,source)
                phase='compile'
                binary=offline.compile_rust(offline.toolchain_root(),scratch,'submission',srcpath,timeout=15)
                compiled=True; phase='runtime'
                if key['kind']=='function':
                    code,stdout,stderr=offline.sandbox(['/candidate/program'],[(binary,'/candidate/program')],timeout=5)
                    verdict='pass' if code==0 and stdout.endswith((witness+'\n').encode()) else 'fail'
                else:
                    verdict='pass'
                    for t in key['tests']:
                        code,stdout,stderr=offline.sandbox(['/candidate/program'],[(binary,'/candidate/program')],stdin=t['stdin'].encode(),timeout=5)
                        if code!=0 or stdout!=t['stdout'].encode(): verdict='fail'; break
        except (ValueError,subprocess.TimeoutExpired) as e: reason=type(e).__name__
        except OSError as e: verdict='unknown'; reason=type(e).__name__
    result={'id':a.case_id,'verdict':verdict,'compiled':compiled,'failed_phase':None if verdict=='pass' else phase,'candidate_sha256':sha(candidate_bytes),'grader_sha256':sha(pathlib.Path(__file__).read_bytes()),'held_sha256':sha(pathlib.Path(a.held).read_bytes()),'reason':reason}
    offline.write_new(out/'result.json',(json.dumps(result,sort_keys=True)+'\n').encode())
    print(json.dumps({'id':a.case_id,'verdict':verdict,'candidate_sha256':result['candidate_sha256']}))
if __name__=='__main__': main()
