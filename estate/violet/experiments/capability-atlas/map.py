#!/usr/bin/env python3
"""Join tested capabilities to the checkpoint records and native tensors they exercised."""
import argparse
from collections import Counter
from functools import lru_cache, partial
from hashlib import sha256
import json
from math import prod
import os
from pathlib import Path
from runpy import run_path
import subprocess
from tempfile import NamedTemporaryFile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
FABRIC_MAP = ROOT / 'experiments/intelligence-modules/observations/fabric-map'
REPORTER = ROOT / 'experiments/composite/fabric/report'
PARENT = Path('/data/violet/public-models/module-survey-01/observations/fabric/snapshots/a42e2d8a-2a67-563f-ad67-9bce7fab40b5/records')
OVERVIEW = {'record_id': 'violet.x26.map.302c458926dc.index.overview.94cb0e8d876de41a',
            'report_id': 'a42e2d8a-2a67-563f-ad67-9bce7fab40b5',
            'record_sha256': '6e34bbefd0aac9acd1dbce3e0056bdab45efa5824fbfc941c6630848d22db36d'}
ARCHIVE = Path('/data/violet/public-models/capability-atlas-01')
LANES = ('ncm', 'structured', 'latent', 'sequence', 'coding', 'composition', 'concepts',
         'provider', 'rust-generation')
KINDS = {'weight_intervention', 'activation_intervention', 'architecture_control', 'task_performance'}
fabric = run_path(str(FABRIC_MAP))
read, reference, canonical = (fabric[k] for k in ('read', 'reference', 'canonical'))


def file_ref(path):
    return {'path': str(path.relative_to(ROOT)), 'sha256': sha256(path.read_bytes()).hexdigest()}


class Inventory:
    def __init__(self, directory):
        self.directory = directory

    @lru_cache(maxsize=None)
    def record(self, report_id, record_id, digest):
        value = read(self.directory / (report_id + '.json'))
        if reference(value) != dict(report_id=report_id, record_id=record_id, record_sha256=digest):
            raise ValueError(f'identity mismatch for {record_id}')
        return value

    def get(self, ref):
        return self.record(ref['report_id'], ref['record_id'], ref['record_sha256'])

    def tensors(self, weights):
        index = {}
        pages = {}
        for ref in weights['group_pages']:
            for group in self.get(ref)['groups']:
                for tensor_page in group['tensors']:
                    pages[tensor_page['report_id']] = tensor_page
        for ref in pages.values():
            page = self.get(ref)
            if page['checkpoint_id'] != weights['id']:
                raise ValueError(f'foreign tensor page {page["record_id"]}')
            for tensor in page['tensors']:
                name = tensor['native_path']
                if name in index:
                    raise ValueError(f'duplicate {weights["id"]} tensor {name}')
                index[name] = {k: tensor[k] for k in ('native_path', 'shape', 'dtype', 'sha256', 'element_count', 'stored_bytes')}
                index[name].update(checkpoint_id=weights['id'], tensor_page=ref)
        if len(index) != weights['summary']['tensor_count']:
            raise ValueError(f'incomplete tensor inventory for {weights["id"]}')
        return index


def observations():
    rows = {}
    for lane in LANES:
        path = HERE / lane / 'claims.json'
        claims = read(path)
        if not isinstance(claims, list):
            raise ValueError(f'{path} must list observations')
        for item in claims:
            for key in ('module', 'capability', 'site', 'observation', 'limitation', 'result'):
                if not isinstance(item.get(key), str) or not item[key].strip():
                    raise ValueError(f'missing {key} in {path}')
            if item['evidence_kind'] not in KINDS or not isinstance(item['tensors'], list):
                raise ValueError(f'unknown intervention or malformed tensor list in {path}')
            result = (ROOT / item['result']).resolve()
            if not result.is_relative_to(path.parent):
                raise ValueError(f'expected a result inside {path.parent}: {result}')
            row = dict(item, source=file_ref(result), lane=lane)
            rows.setdefault(item['module'], []).append(row)
    return rows


def edit_flow():
    path = HERE / 'editflow/module.json'
    extra = read(path)
    result_path = path.with_name('result.json')
    result = read(result_path)
    checkpoint, = extra['checkpoints']
    manifest = ROOT / checkpoint['tensor_manifest']
    if (extra['result_sha256'] != file_ref(result_path)['sha256'] or checkpoint != result['weights']
            or checkpoint['tensor_manifest_sha256'] != file_ref(manifest)['sha256']):
        raise ValueError('supplementary checkpoint, manifest or result identity mismatch')
    inventory = read(manifest)
    shapes = {name: (shape, dtype) for name, shape, dtype in inventory['tensors']}
    if (inventory['checkpoint_sha256'] != checkpoint['sha256'] or len(shapes) != checkpoint['tensor_count']
            or sum(prod(shape) for shape, _ in shapes.values()) != checkpoint['parameters']):
        raise ValueError('supplementary tensor inventory mismatch')
    for row in extra['observations']:
        if (set(row['tensors']) != {b['native_path'] for b in row['bindings']}
                or row['evidence_kind'] not in KINDS or ROOT / row['evidence'] != result_path):
            raise ValueError(f'unbound supplementary evidence in {row["capability"]}')
        row.update(source=file_ref(result_path), lane='editflow')
        for binding in row['bindings']:
            name = binding['native_path']
            intervention = result['intervention']['tensors'][name]
            if (shapes[name] != (binding['shape'], binding['dtype'])
                    or {binding['sha256']} != {intervention['original_sha256'], intervention['restored_sha256']}):
                raise ValueError(f'supplementary tensor mismatch at {name}')
    return dict(extra, cohort='supplementary', source=file_ref(path))


def compile_map(directory):
    prior = Inventory(directory)
    overview = prior.get(OVERVIEW)
    claims = observations()
    modules = []
    for link in overview['modules']:
        module = prior.get(link)
        name = module['module_id']
        files = []
        indices = {}
        for ref in module['weights'].get('inventories', []):
            weight = prior.get(ref)
            if module['module_kind'] == 'learned-checkpoint':
                indices[weight['id']] = prior.tensors(weight)
            files.append({'checkpoint_id': weight['id'], 'files': weight['native_files'],
                          'revision': weight['revision'], 'tensor_count': weight['summary']['tensor_count'],
                          'stored_element_count': weight['summary']['element_count'],
                          'fabric': ref})
        rows = claims.pop(name, [])
        if module['module_kind'] == 'learned-checkpoint' and not rows:
            raise ValueError(f'no new lane evidence for released module {name}')
        for row in rows:
            bindings = []
            for field in ('tensors', 'runtime_parameters'):
                for tensor in row.get(field, []):
                    eligible = [d[tensor] for checkpoint, d in indices.items()
                                if tensor in d and row.get('checkpoint_id', checkpoint) == checkpoint]
                    if len(eligible) != 1:
                        raise ValueError(f'{name}: {tensor!r} resolves to {len(eligible)} stored tensors')
                    bindings.append(dict(eligible[0], claim_field=field))
            row['bindings'] = bindings
        modules.append({'module': name, 'kind': module['module_kind'], 'bundle': module['bundle_id'],
                        'implementation': module.get('identity', {}).get('implementation'),
                        'design': module['calculation']['description'], 'prior_task': module['task'],
                        'input': module['input'], 'output': module['output'],
                        'original_module': {k: link[k] for k in OVERVIEW},
                        'checkpoints': files, 'observations': rows})
    if claims:
        raise ValueError(f'unmapped modules: {sorted(claims)}')
    extra = edit_flow()
    if extra['module'] in {m['module'] for m in modules} or not extra['checkpoints'] or not extra['observations']:
        raise ValueError('supplemental checkpoint identity or evidence is missing or duplicated')
    modules.append(extra)
    return dict(schema='violet.capability-atlas/v1', parent=OVERVIEW,
                protocol=file_ref(HERE / 'protocol.md'),
                claim_sources=[file_ref(HERE / lane / 'claims.json') for lane in LANES] + [extra['source']],
                modules=modules)


def save(path, value):
    with NamedTemporaryFile(mode='w', encoding='utf-8', dir=path.parent, delete=False) as stream:
        pending = Path(stream.name)
        try:
            json.dump(value, stream, ensure_ascii=False, allow_nan=False, indent=2)
            stream.write('\n')
            stream.flush()
            os.fsync(stream.fileno())
            pending.replace(path)
        finally:
            pending.unlink(missing_ok=True)


def send_record(campaign, category, body):
    out = campaign / 'map-records'
    out.mkdir(mode=0o700, exist_ok=True)
    ident = sha256(canonical(body)).hexdigest()[:20]
    record = dict(body, record_id=f'violet.capability-atlas.{category}.{ident}')
    path = out / (ident + '.json')
    save(path, record)
    response = json.loads(subprocess.check_output([REPORTER, campaign, path]))
    expected = reference(record)
    if not response['query_visible'] or any(response[k] != v for k, v in expected.items()):
        raise ValueError(f'canonical readback failed for {record["record_id"]}')
    return dict(expected, canonical_id=response['canonical_id'])


def publish_documents(submit, embedded):
    # Preserve the exact UTF-8 bytes for independent reassembly of signed local evidence.
    # The conservative page budget includes JSON escaping and the Fabric envelope.
    evidence = []
    for source in embedded:
        source = source.resolve()
        ref = file_ref(source)
        document = source.read_bytes().decode('utf-8')
        pages = []
        start = 0
        while start < len(document):
            end = min(start + 16000, len(document))
            while len(canonical(document[start:end])) > 20000:
                end = start + (end - start) // 2
            if end < len(document):
                newline = document.rfind('\n', start, end)
                if newline >= start:
                    end = newline + 1
            body = dict(schema='violet.capability-atlas.evidence/v1', source=ref,
                        page=len(pages), start_character=start, text=document[start:end])
            pages.append(submit('evidence', body))
            start = end
        groups = []
        for offset in range(0, len(pages), 40):
            groups.append(submit('pages', dict(source=ref, first_page=offset, pages=pages[offset:offset+40])))
        document_index = submit('document', dict(source=ref, page_count=len(pages), groups=groups))
        evidence.append(dict(source=ref, page_count=len(pages), **document_index))

    return evidence


def publish(atlas, campaign, supporting, embedded):
    submit = partial(send_record, campaign)
    evidence = publish_documents(submit, embedded)
    links = []
    for module in atlas['modules']:
        if module['observations']:
            ref = submit('module', {'schema': atlas['schema'], **module})
            links.append(dict(module=module['module'], new_observations=len(module['observations']), **ref))
        else:
            links.append(dict(module=module['module'], new_observations=0, **module['original_module']))
    digest = sha256(canonical(atlas)).hexdigest()
    body = dict(schema=atlas['schema'], parent=atlas['parent'], atlas_sha256=digest,
                interim_pivots=read(HERE / 'pivots.json'),
                supporting=[file_ref(p.resolve()) for p in supporting], evidence=evidence, modules=links)
    return dict(overview=submit('overview', body), modules=links, evidence=evidence, atlas_sha256=digest)


def verify_publication(atlas, publication, campaign, prior_directory):
    config = read(Path('/data/violet/composite-v1/fabric/env'))
    checked = set()

    def fetch(ref):
        path = campaign / 'map-records' / (ref['record_id'].rsplit('.', 1)[1] + '.json')
        value = read(path)
        if reference(value) != {k: ref[k] for k in OVERVIEW}:
            raise ValueError(f'local record differs from publication at {path}')
        receipt = fabric['receipt_for'](campaign, ref)
        fabric['live_record'](config, ref, receipt, value)
        checked.add(ref['report_id'])
        return value

    overview = fetch(publication['overview'])
    if (overview['modules'] != publication['modules'] or overview['evidence'] != publication['evidence']
            or overview['atlas_sha256'] != sha256(canonical(atlas)).hexdigest()):
        raise ValueError('published overview differs from the compiled map')
    prior = Inventory(prior_directory)
    prior_campaign = prior_directory.parents[4]

    def check_prior(ref):
        fabric['live_record'](config, ref, fabric['receipt_for'](prior_campaign, ref), prior.get(ref))
        checked.add(ref['report_id'])

    check_prior(atlas['parent'])
    for module, link in zip(atlas['modules'], overview['modules'], strict=True):
        if module['observations']:
            body = fetch(link)
            del body['record_id']
            if body != {'schema': atlas['schema'], **module}:
                raise ValueError(f'published module differs at {module["module"]}')
        elif any(link[k] != v for k, v in module['original_module'].items()):
            raise ValueError(f'historical module link differs at {module["module"]}')
        else:
            check_prior(link)
    pages = 0
    for entry in overview['evidence']:
        manifest = fetch(entry)
        if manifest['source'] != entry['source']:
            raise ValueError('document source identity mismatch')
        contents = []
        offset = 0
        for group_ref in manifest['groups']:
            group = fetch(group_ref)
            if group['source'] != entry['source'] or group['first_page'] != len(contents):
                raise ValueError('document group order mismatch')
            for page_ref in group['pages']:
                page = fetch(page_ref)
                if (page['source'] != entry['source'] or page['page'] != len(contents)
                        or page['start_character'] != offset):
                    raise ValueError('document page order mismatch')
                contents.append(page['text'])
                offset += len(page['text'])
        source = ROOT / entry['source']['path']
        if (len(contents) != entry['page_count'] or manifest['page_count'] != len(contents)
                or file_ref(source) != entry['source']
                or ''.join(contents).encode('utf-8') != source.read_bytes()):
            raise ValueError(f'published content does not reassemble to {source}')
        pages += len(contents)
    return dict(overview=publication['overview'], modules=len(atlas['modules']),
                documents=len(overview['evidence']), evidence_pages=pages, live_records=len(checked),
                exact_document_reassembly=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--prior-records', type=Path, default=PARENT)
    parser.add_argument('--atlas', type=Path, default=HERE / 'map.json')
    action = parser.add_subparsers(dest='action', required=True)
    action.add_parser('build')
    action.add_parser('check')
    show = action.add_parser('find')
    show.add_argument('text')
    stage = action.add_parser('stage-evidence', help='record completed evidence before the full campaign closes')
    stage.add_argument('--campaign', default=ARCHIVE, type=Path)
    stage.add_argument('--receipt', required=True, type=Path)
    stage.add_argument('evidence', nargs='+', type=Path)
    verify = action.add_parser('verify-publication', help='query Fabric and reassemble published documents')
    verify.add_argument('--campaign', default=ARCHIVE, type=Path)
    verify.add_argument('--receipt', default=HERE / 'publication.json', type=Path)
    verify.add_argument('--proof', required=True, type=Path)
    send = action.add_parser('publish')
    send.add_argument('--campaign', default=ARCHIVE, type=Path)
    send.add_argument('--receipt', required=True, type=Path)
    send.add_argument('--embed', action='append', default=[], type=Path,
                      help='publish an exact copy of reviewed evidence with canonical page references')
    send.add_argument('supporting', nargs='+', type=Path)
    args = parser.parse_args()
    if args.action == 'stage-evidence':
        save(args.receipt, publish_documents(partial(send_record, args.campaign), args.evidence))
        return
    if args.action == 'find':
        atlas = read(args.atlas)
        matches = []
        for module in atlas['modules']:
            include_all = args.text.casefold() in module['module'].casefold()
            for row in module['observations']:
                if include_all or args.text.casefold() in canonical(row).decode().casefold():
                    matches.append({'module': module['module'], **row})
        print(json.dumps(matches, ensure_ascii=False, indent=2))
        return
    atlas = compile_map(args.prior_records)
    if args.action == 'build':
        save(args.atlas, atlas)
    elif read(args.atlas) != atlas:
        raise ValueError('tracked atlas differs from its sources')
    if args.action == 'publish':
        save(args.receipt, publish(atlas, args.campaign, args.supporting, args.embed))
    elif args.action == 'verify-publication':
        save(args.proof, verify_publication(atlas, read(args.receipt), args.campaign, args.prior_records))
    print(dict(Counter(m['kind'] for m in atlas['modules'])))


if __name__ == '__main__':
    main()
