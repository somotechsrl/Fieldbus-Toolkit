"""Drive Windows UI tests in the container's virtual X display."""
import pathlib
import subprocess

root = pathlib.Path('/work')
process = subprocess.Popen([
    'wine', str(root / 'build/windows/Fieldbus-Toolkit/runtime/python.exe'),
    r'Z:\work\tests\windows_msi_ui.py'], stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
    text=True, encoding='utf-8', errors='replace')
for line in process.stdout:
    print(line.rstrip(), flush=True)
    if line.startswith('SCREENSHOT '):
        name = line.strip().split()[1]
        subprocess.run(['import', '-window', 'root', str(root / 'build' / f'msi-{name}.png')], check=True)
assert process.wait(timeout=15) == 0
