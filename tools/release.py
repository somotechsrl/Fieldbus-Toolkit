"""Increment once, then build all packages in containers using that version."""
import argparse
import hashlib
import os
import pathlib
import shlex
import shutil
import subprocess
from release_version import ROOT, advance_version, read_version

MANUAL_IMAGE = 'nowireos-playwright:local'

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--bump', choices=['patch','minor','major'], default='patch')
    parser.add_argument('--reuse-version', action='store_true', help='Ricostruisce la release corrente senza incrementare')
    parser.add_argument('--prepare-only', action='store_true', help='Prepara la versione senza avviare le build')
    options = parser.parse_args()
    version = read_version() if options.reuse_version else advance_version(options.bump)
    print('Release ' + version, flush=True)
    if options.prepare_only:
        return
    docker = ['docker'] if os.access('/var/run/docker.sock', os.W_OK) else ['sudo','-n','docker']
    image = 'fieldbus-toolkit:rust-windows'
    subprocess.run(docker + ['build', '--target', 'windows', '-f', 'packaging/Dockerfile.rust',
                              '-t', image, '.'], cwd=ROOT, check=True)
    owner = f'{os.getuid()}:{os.getgid()}'
    manual = ['python3', 'tools/build-manual.py', '/work/build/rust-target/release/Fieldbus-Toolkit', '/work/build/manual']
    for command in [
        ['env', 'CARGO_TARGET_DIR=/work/build/rust-target', 'cargo', 'test', '--locked', '--offline', '--workspace'],
        ['env', 'CARGO_TARGET_DIR=/work/build/rust-target', 'cargo', 'build', '--locked', '--offline', '--release'],
        manual,
        ['sh', 'tools/package-linux.sh'],
        ['python3', 'tools/package-windows.py'],
        ['python3', 'tools/package-msi.py'],
    ]:
        # Outputs are returned to the invoking user even when a step fails.
        script = f'{shlex.join(command)}; status=$?; mkdir -p dist; chown -R {owner} dist build; exit $status'
        # The manual is rendered with real screenshots in the Playwright image.
        container = (['--ipc=host', '-u', owner, '-w', '/work', '-e', 'HOME=/tmp', MANUAL_IMAGE]
                     if command is manual else [image])
        subprocess.run(docker + ['run', '--rm', '--network', 'none', '-v', str(ROOT) + ':/work', *container,
                       'sh', '-c', script], cwd=ROOT, check=True)
    dist = ROOT / 'dist'
    manuals = []
    for manual in sorted((ROOT / 'build/manual').glob('Fieldbus-Toolkit-manual-*.pdf')):  # one per language
        name = f'{manual.stem}_{version}.pdf'
        shutil.copyfile(manual, dist / name)
        manuals.append(name)
    names = [f'fieldbus-toolkit_{version}_amd64.deb', f'fieldbus-toolkit_{version}_windows-x64.zip',
             f'fieldbus-toolkit_{version}_windows-x64.msi', *manuals]
    checksums = ''.join(hashlib.sha256((dist/name).read_bytes()).hexdigest()+'  '+name+'\n' for name in names)
    destination = ROOT / 'build' / ('release-' + version)
    destination.mkdir(parents=True, exist_ok=True)
    (destination/'SHA256SUMS').write_text(checksums)
    print('Pacchetti e checksum pronti per la verifica: ' + version, flush=True)

if __name__ == '__main__':
    main()
