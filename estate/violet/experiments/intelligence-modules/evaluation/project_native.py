#!/usr/bin/env python3
"""Project published NCM test inputs and compare XSum token order."""
import hashlib, json, pickle
from pathlib import Path
from transformers import AutoTokenizer
root = Path('/data/violet/public-models/module-survey-01')
private = root/'grader-private'
def load(name):
    with (private/name).open('rb') as f: return pickle.load(f)
def save(path, rows):
    path.write_text(''.join(json.dumps(x, ensure_ascii=False, separators=(',', ':'))+'\n' for x in rows), encoding='utf8')
    print(path, hashlib.sha256(path.read_bytes()).hexdigest())
tok=AutoTokenizer.from_pretrained('/data/violet/public-models/baselines/gpt2/607a30d783dfa663caf39e06633721c8d4cfcd7e',local_files_only=True)
articles=[json.loads(line) for line in (root/'public/xsum-16.jsonl').read_text().splitlines()]
native=load('xsum-passages.pickle')
rows=[]
for i, article in enumerate(articles):
    original=tok.encode(article['case']['text'], add_special_tokens=False)
    upstream=list(native[i]); prefix=original[:512]
    native_prefix=upstream[:512]
    assert native_prefix[:len(prefix)]==prefix and all(x==50257 for x in native_prefix[len(prefix):])
    print('xsum', i, article['id'], 'original',len(original),'native',len(upstream),'matched_with_padding',True)
    article['case']['text']=tok.decode(prefix, clean_up_tokenization_spaces=False)
    assert tok.encode(article['case']['text'],add_special_tokens=False)==prefix
    rows.append(article)
save(root/'public/xsum-16-prefix512.jsonl',rows)
boards=load('sudoku-easy-puzzles.pickle')
rows=[]
for i, board in enumerate(boards[:16]):
    assert len(board)==91 and board[0]==11 and board[-1]==11 and all(board[10*j]==10 for j in range(1,9))
    cells=[x for x in board if x not in (10,11)]
    assert len(cells)==81 and all(0<=x<=9 for x in cells)
    rows.append({'id':f'sudoku-easy-{i:04d}','case':{'kind':'sudoku_board','cells':''.join(map(str,cells))}})
save(root/'public/sudoku-easy-16.jsonl',rows)
