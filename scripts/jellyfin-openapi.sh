#!/usr/bin/env bash
# Refresh the Jellyfin OpenAPI fixture used by the contract tests.
# It keeps the spec paths that match the routes declared in src/jellyfin/mod.rs
# plus the schemas they reference, so the fixture stays small.
set -euo pipefail
cd "$(dirname "$0")/.."

url="${JELLYFIN_OPENAPI_URL:-https://api.jellyfin.org/openapi/jellyfin-openapi-stable.json}"
tmp=$(mktemp)
trap 'rm -f "$tmp"' EXIT

curl -fsSL "$url" -o "$tmp"

python3 - "$tmp" src/jellyfin/mod.rs tests/jellyfin/jellyfin-openapi.json <<'PY'
import json
import re
import sys

source_spec, rust_source, output = sys.argv[1:]
spec = json.load(open(source_spec))
source = open(rust_source).read()
routes = re.findall(r'\.route(?:_ci)?\(\s*"([^"]+)"', source)

def normalize(path):
    return re.sub(r'\{[^}]+\}', '{}', path)

by_normalized = {normalize(path): path for path in spec['paths']}
kept_paths = sorted({
    by_normalized[normalize(route)]
    for route in routes
    if normalize(route) in by_normalized
})

def collect_refs(value):
    found = set()
    if isinstance(value, dict):
        for key, item in value.items():
            if key == '$ref' and isinstance(item, str) and item.startswith('#/components/schemas/'):
                found.add(item.rsplit('/', 1)[-1])
            else:
                found |= collect_refs(item)
    elif isinstance(value, list):
        for item in value:
            found |= collect_refs(item)
    return found

schemas = spec['components']['schemas']
kept_schemas = set()
for path in kept_paths:
    kept_schemas |= collect_refs(spec['paths'][path])
while True:
    added = set()
    for name in kept_schemas:
        added |= collect_refs(schemas.get(name, {}))
    if added <= kept_schemas:
        break
    kept_schemas |= added

trimmed = {
    'openapi': spec['openapi'],
    'info': spec['info'],
    'paths': {path: spec['paths'][path] for path in kept_paths},
    'components': {
        'schemas': {name: schemas[name] for name in sorted(kept_schemas) if name in schemas},
    },
}
with open(output, 'w') as handle:
    json.dump(trimmed, handle, separators=(',', ':'))
    handle.write('\n')
print(f'{output}: {len(kept_paths)} paths, {len(kept_schemas)} schemas')
PY
