# CoGenT validation selector

Run this script from the independent grader workspace after freezing the retired-set bytes, key commitment and source revision. It implements the [prospective selection rule](../cogent-systematicity-admission.md). The only question executor is the pinned native CLEVR Python release. Source colors, shapes, geometry and directed relationships come from the official validation records. Original and each single-edit scene have their own lazily populated attribute cache. The grader uses original image bytes throughout.

```sh
python3 selector.py --metadata CLEVR_CoGenT_v1.0_no_images.zip \
  --images CLEVR_CoGenT_v1.0.zip --engine question_engine.py \
  --retired retired.json --key custody.key --output-new private-run
```

The retired JSON holds `images` with arrays of integer scene indices under `A` and `B`, `question_families` with exposed integer template identifiers, `skeleton_sha256` with exposed canonical DAG digests, `parent_by_image` mapping `A:17`-style identities to independently known generating-parent labels, and `retired_parents` containing excluded labels. A missing parent mapping defaults to the unique split/source index for allocation. This default supplies no independent-generation evidence and the custodian must separately adjudicate residual shared generators. Retire repeated exact PNGs and scene content across both releases. Re-encoded duplicates and unreported source relationships require the separate provenance audit.

HMAC-SHA256 uses a secret of at least 32 bytes, followed internally by independent domain names, a NUL separator and compact, sorted-key UTF-8 JSON identities. The key priority uses `["shape",[family,domain,skeleton_digest]]` with the actual focal shape filling the first field. Record and alias identities are `[split,image_index,question_index]`. Break priority ties lexically by the corresponding source tuple. For each key, take the first remaining A that permits two B, then take B in source-priority order with disjoint source/parent/render/PNG identities. Each class cycles keys and takes at most one block per key visit. The archive and reference engine SHA256s are checked against the frozen originals before output.

Only `legal/` contains transferable inputs. Its shuffled opaque rows carry the untouched native question, path to the original PNG and a transport hash. `private/` retains source identities, evidence of eligibility, answers, and the dependence mapping. The aggregate summary distinguishes the matching quota from a conditional best-case sign bound. Custody must separately check source provenance, budget and candidate admission, and withhold all grader files from candidates. The registered visual budget can fail even when source selection succeeds.

Synthetic regression fixtures run with `python3 -m unittest discover -s .` in this directory. They cover dual intervention witnesses, ambiguous and multiple matches, strict sphere controls, DAG sharing, prohibited asset reuse and transitive dependence. The independent engine qualification was 16/16 original development answers; this implementation still requires a full-source custody receipt.
