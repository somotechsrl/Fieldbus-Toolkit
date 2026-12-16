"""Build the Rust executable and stage the Windows ZIP and MSI payload."""
import os
import pathlib
import shutil
import subprocess
import tempfile
import zipfile

from release_version import ROOT, read_version


def main():
    version = read_version()
    target = ROOT / 'build/rust-cross'
    environment = dict(os.environ, CARGO_TARGET_DIR=str(target))
    subprocess.run(
        ['cargo', 'build', '--locked', '--offline', '--release', '--target', 'x86_64-pc-windows-gnu'],
        cwd=ROOT, env=environment, check=True,
    )
    staging = ROOT / 'build/rust-windows'
    staging.mkdir(parents=True, exist_ok=True)
    dist = ROOT / 'dist'
    dist.mkdir(exist_ok=True)
    archive = dist / f'fieldbus-toolkit_{version}_windows-x64.zip'
    with tempfile.TemporaryDirectory(dir=staging) as folder:
        workspace = pathlib.Path(folder)
        payload = workspace / 'Fieldbus-Toolkit'
        payload.mkdir()
        executable = payload / 'Fieldbus-Toolkit.exe'
        shutil.copyfile(target / 'x86_64-pc-windows-gnu/release/Fieldbus-Toolkit.exe', executable)
        subprocess.run(['x86_64-w64-mingw32-strip', '--strip-unneeded', str(executable)], check=True)
        subprocess.run(['sh', 'tools/build-native.sh', 'windows'], cwd=ROOT, check=True,
                       env=dict(environment, NATIVE_OUTPUT=str(payload / 'native')))
        for path in ('vendor/provenance.json', 'vendor/yasdi-src.zip', 'vendor/yasdi_reader.c', 'tools/build-native.sh'):
            destination = payload / 'licenze' / path
            destination.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(ROOT / path, destination)
        shutil.copyfile(ROOT / 'README.md', payload / 'LEGGIMI.md')
        manuals = sorted((ROOT / 'build/manual').glob('Fieldbus-Toolkit-manual-*.*'))
        assert manuals, 'manuale non generato'
        for manual in manuals:  # one HTML and one PDF per language
            shutil.copyfile(manual, payload / manual.name)
        shutil.copyfile(ROOT / 'VALIDATION.md', payload / 'COLLAUDO.md')
        temp_zip = workspace / archive.name
        with zipfile.ZipFile(temp_zip, 'w', zipfile.ZIP_DEFLATED) as output:
            for path in sorted(payload.rglob('*')):
                if path.is_file():
                    output.write(path, path.relative_to(workspace))
        destination = staging / payload.name
        if destination.exists():
            shutil.rmtree(destination)
        payload.rename(destination)
        (staging / 'version.txt').write_text(version + '\n')
        shutil.move(temp_zip, archive)
    print(destination)


if __name__ == '__main__':
    main()
