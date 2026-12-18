#!/usr/bin/env python3
"""Refresh the Modbus map bundle embedded in the program, format 2 only.

Downloads anonymously, from a release of the public repository
somotechsrl/Modbus-Maps (the latest one, or --tag), the format 2 assets
`manifest-v2.json`, `catalog-v2.json` and `fields_en.json`, checks the bundle
against its manifest and writes them to vendor/modbus-maps with `release.json`
(tag, address, date and SHA-256 of every file). The Toolkit only reads
Modbus-Maps: nothing is ever sent or written there.

The program checks the embedded bundle with the same rules as an import
(`cargo test` fails if it is not valid).
"""
import argparse
import hashlib
import json
import pathlib
import urllib.request

ROOT = pathlib.Path(__file__).resolve().parents[1]
TARGET = ROOT / 'vendor/modbus-maps'
API = 'https://api.github.com/repos/somotechsrl/Modbus-Maps'
ASSETS = ('manifest-v2.json', 'catalog-v2.json', 'fields_en.json')
LIMIT = 8 << 20


def get(url, accept):
    request = urllib.request.Request(url, headers={'Accept': accept, 'User-Agent': 'Fieldbus-Toolkit-refresh',
                                                   'X-GitHub-Api-Version': '2022-11-28'})
    with urllib.request.urlopen(request, timeout=60) as response:
        data = response.read(LIMIT + 1)
    if len(data) > LIMIT:
        raise SystemExit(f'{url}: troppo grande')
    return data


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument('--tag', help='release da incorporare (predefinita: l’ultima)')
    options = parser.parse_args()
    path = f'tags/{options.tag}' if options.tag else 'latest'
    release = json.loads(get(f'{API}/releases/{path}', 'application/vnd.github+json'))
    urls = {asset['name']: asset['browser_download_url'] for asset in release.get('assets', [])}
    missing = [name for name in ASSETS if name not in urls]
    if missing:
        raise SystemExit(f"Release {release.get('tag_name')} senza {', '.join(missing)}")
    files = {name: get(urls[name], 'application/octet-stream') for name in ASSETS}
    manifest = json.loads(files['manifest-v2.json'])
    data = files['catalog-v2.json']
    digest = hashlib.sha256(data).hexdigest()
    bundle = json.loads(data)
    checks = [manifest.get('schema_version') == 2 == bundle.get('schema_version'),
              manifest.get('sha256') == digest, manifest.get('size') == len(data),
              manifest.get('map_count') == len(bundle.get('maps', []))]
    if not all(checks):
        raise SystemExit('Pacchetto formato 2 non corrispondente al manifest')
    TARGET.mkdir(parents=True, exist_ok=True)
    for name, content in files.items():
        (TARGET / name).write_bytes(content)
    provenance = {
        'repository': 'https://github.com/somotechsrl/Modbus-Maps',
        'tag': release['tag_name'],
        'html_url': release['html_url'],
        'published_at': release['published_at'],
        'version': manifest['version'],
        'map_count': manifest['map_count'],
        'sha256': {name: hashlib.sha256(content).hexdigest() for name, content in files.items()},
    }
    (TARGET / 'release.json').write_text(json.dumps(provenance, indent=2, ensure_ascii=False) + '\n')
    print(f"{release['tag_name']}: {manifest['map_count']} mappe, versione {manifest['version']}")


if __name__ == '__main__':
    main()
