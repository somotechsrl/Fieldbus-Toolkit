"""Drive the MSI dialogs in the container's virtual X display (run with xvfb-run)."""
import pathlib
import runpy
import subprocess
from wine_prefix import prepare

prepare()

root = pathlib.Path('/work')
version = runpy.run_path(str(root / 'fieldbus_toolkit/__init__.py'))['__version__']
driver = root / 'build/windows_msi_ui.exe'
subprocess.run(['x86_64-w64-mingw32-gcc', '-municode', '-O2', '-Wall', '-Wextra', '-Werror',
                str(root / 'tests/windows_msi_ui.c'), '-o', str(driver), '-luser32'], check=True)
process = subprocess.Popen(['wine', str(driver), f'Z:\\work\\dist\\fieldbus-toolkit_{version}_windows-x64.msi', version],
                           stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True, encoding='utf-8', errors='replace')
for line in process.stdout:
    print(line.rstrip(), flush=True)
    if line.startswith('SCREENSHOT '):
        name = line.strip().split()[1]
        subprocess.run(['import', '-window', 'root', str(root / 'build' / f'msi-{name}.png')], check=True)
assert process.wait(timeout=120) == 0
