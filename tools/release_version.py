"""One version source for package metadata, installers and release preparation."""
import pathlib
import re
import runpy

ROOT = pathlib.Path(__file__).resolve().parents[1]
SOURCE = ROOT / 'fieldbus_toolkit/__init__.py'

def read_version():
    version = runpy.run_path(str(SOURCE))['__version__']
    if not re.fullmatch(r'\d+\.\d+\.\d+', version):
        raise ValueError('Versione non valida: atteso major.minor.patch')
    major, minor, patch = map(int, version.split('.'))
    if major > 255 or minor > 255 or patch > 65535:
        raise ValueError('Versione oltre i limiti Windows Installer')
    return version

def advance_version(part='patch'):
    values = list(map(int, read_version().split('.')))
    index = ('major','minor','patch').index(part)
    values[index] += 1
    for following in range(index + 1, 3):
        values[following] = 0
    if values[0] > 255 or values[1] > 255 or values[2] > 65535:
        raise ValueError('Versione oltre i limiti Windows Installer')
    version = '.'.join(map(str, values))
    SOURCE.write_text('__version__=' + repr(version) + '\n')
    return version

if __name__ == '__main__':
    print(read_version())
