#!/usr/bin/env python3
"""Copy only active Rust CLI dependency notices and toolchain notices."""
import json, re, shutil, sys
from pathlib import Path
repo, output, sysroot, metadata, graph = map(Path, sys.argv[1:])
active = set()
for line in graph.read_text().splitlines():
    match = re.match(r'^([\w-]+) v(\S+)', line)
    if match:
        active.add(match.groups())
if not active:
    raise SystemExit('empty active Cargo graph')
output.mkdir(parents=True, exist_ok=True)
shutil.copyfile(repo/'LICENSE', output/'LICENSE')
pattern = re.compile(r'^(?:.*[-_])?(licen[cs]e|copying|copyright|notice|ofl|unlicense)([_.-].*|s)?$', re.I)
items = []
for package in json.loads(metadata.read_text())['packages']:
    key = package['name'], package['version']
    if key not in active or not package['source']:
        continue
    if not (package['license'] or package['license_file']):
        raise SystemExit(f'active crate without license metadata: {key}')
    root = Path(package['manifest_path']).parent.resolve()
    files = {f.relative_to(root) for f in root.rglob('*') if f.is_file() and f.resolve().is_relative_to(root) and (
        pattern.fullmatch(f.name) or 'licenses' in [part.lower() for part in f.relative_to(root).parts[:-1]])}
    if package['license_file']:
        path = (root/package['license_file']).resolve()
        if not path.is_relative_to(root) or not path.is_file():
            raise SystemExit(f'invalid explicit notice: {key}')
        files.add(path.relative_to(root))
    if not files:
        raise SystemExit(f'active crate without bundled notice: {key}; review exact upstream version')
    for path in sorted(files):
        target = output/'crates'/'-'.join(key)/path
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(root/path, target)
    items.append({'name':key[0],'version':key[1],'license':package['license'],'notices':[str(x) for x in sorted(files)]})
if not items:
    raise SystemExit('no active registry dependencies')
root = sysroot/'share/doc/rust'
files = [f for f in root.rglob('*') if f.is_file() and (pattern.fullmatch(f.name) or 'licenses' in f.relative_to(root).parts[:-1])]
if not files:
    raise SystemExit('Rust toolchain notices absent')
for path in sorted(files):
    target = output/'rust-toolchain'/path.relative_to(root)
    target.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(path,target)
(output/'dependency-licenses.json').write_text(json.dumps(sorted(items,key=lambda x:(x['name'],x['version'])), indent=2)+'\n')
print(f'Preserved active notices for {len(items)} Cargo registry crates and Rust toolchain')
