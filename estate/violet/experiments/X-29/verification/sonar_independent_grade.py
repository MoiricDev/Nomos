#!/usr/bin/env python3
"""Recompute official SacreBLEU chrF++ from frozen released output bytes."""
import hashlib,json
from pathlib import Path
from sacrebleu.metrics import CHRF
p=Path('/data/violet/x29-runs/sonar'); hashes={'native-v1/decode.json':'96e0e4e12732f03b0a69e8e5f9d4f1dfbbd474035201cf34f2b580c60167f780','native-v1/marian.json':'2700bf3f73a1e7f5356d53712da071405f3ed0c6234848cc6830bdd8d3243ba1','source/flores200_dataset/devtest/fra_Latn.devtest':'82f5b000db419ef9254eea7857cce82943b361090942f17ed696e3dce2944f42','source/flores200_dataset/devtest/eng_Latn.devtest':'612e9fbe87997617c0fa8fa8929654a4f49b728d96738112c2b86ef6a1d78d88'}
for n,h in hashes.items():assert hashlib.sha256((p/n).read_bytes()).hexdigest()==h
s=json.loads((p/'native-v1/decode.json').read_bytes());m=json.loads((p/'native-v1/marian.json').read_bytes());ref=(p/'source/flores200_dataset/devtest/fra_Latn.devtest').read_text().splitlines()[:8];en=(p/'source/flores200_dataset/devtest/eng_Latn.devtest').read_text().splitlines()[:8];assert all(len(s[k])==8 for k in ('french','restored_french','shuffled_french')) and len(m['french'])==8 and len(ref)==8
metric=CHRF(word_order=2);scores={k:metric.corpus_score(v,[ref]).score for k,v in [('sonar',s['french']),('shuffled',s['shuffled_french']),('marian',m['french'])]};print(json.dumps({'reference':'FLORES-200 devtest, first 8 rows','scores':scores,'restored_translation_exact':sum(a==b for a,b in zip(s['french'],s['restored_french'])),'signature':str(metric.get_signature()),'scope':'frozen outputs and source text; no independent model execution'},sort_keys=True))
