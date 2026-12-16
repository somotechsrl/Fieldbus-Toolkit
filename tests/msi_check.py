"""Install, run and remove the MSI in a disposable Wine container."""
import hashlib,json,os,pathlib,socket,struct,subprocess,threading,runpy
from wine_prefix import prepare

prepare()

root = pathlib.Path('/work')
__version__ = runpy.run_path(str(root / 'fieldbus_toolkit/__init__.py'))['__version__']
prefix = pathlib.Path(os.environ['WINEPREFIX'])
msi = 'Z:\\work\\dist\\fieldbus-toolkit_' + __version__ + '_windows-x64.msi'
properties = subprocess.check_output(['msiinfo', 'export', str(root / 'dist' / f'fieldbus-toolkit_{__version__}_windows-x64.msi'), 'Property'], text=True)
assert f'ProductVersion\t{__version__}' in properties
assert 'ARPPRODUCTICON\tFieldbusToolkit.ico' in properties
previous_version = os.environ.get('MSI_PREVIOUS_VERSION', '0.1.5')
previous_name = f'fieldbus-toolkit_{previous_version}_windows-x64.msi'
previous_msi = 'Z:\\work\\dist\\' + previous_name

def wine(*args, **kwargs):
    result = subprocess.run(['wine', *args], capture_output=True, text=True, timeout=90, **kwargs)
    assert result.returncode == 0, (args, result.returncode, result.stdout, result.stderr)
    return result

if os.environ.get('MSI_TEST_UPGRADE') == '1':
    wine('msiexec', '/i', previous_msi, '/qn', '/L*v', r'Z:\work\build\msi-previous-install.log')
wine('msiexec', '/i', msi, '/qn', '/L*v', r'Z:\work\build\msi-install.log')
install = prefix / 'drive_c/Program Files/Fieldbus Toolkit'
assert install.is_dir(), list((prefix / 'drive_c/Program Files').iterdir())
payload = root / 'build/rust-windows/Fieldbus-Toolkit'
files = [p for p in payload.rglob('*') if p.is_file()]
installed = sorted(str(p.relative_to(install)) for p in install.rglob('*') if p.is_file())
assert installed == sorted(str(p.relative_to(payload)) for p in files), 'File residui o mancanti: ' + str(set(installed) ^ {str(p.relative_to(payload)) for p in files})
for path in files:
    dest = install / path.relative_to(payload)
    assert dest.is_file(), dest
    assert hashlib.sha256(path.read_bytes()).digest() == hashlib.sha256(dest.read_bytes()).digest(), dest
links = list((prefix / 'drive_c').rglob('Fieldbus Toolkit.lnk'))
assert any('Start Menu' in str(link) for link in links), 'Collegamento menu Start mancante'
# Wine maps user desktops to symlinks outside drive_c; rglob does not follow them.
public_link = prefix / 'drive_c/users/Public/Desktop/Fieldbus Toolkit.lnk'
assert public_link.is_file(), 'Collegamento sul desktop pubblico mancante'
desktop_links = [public_link]
links.extend(desktop_links)
if os.environ.get('MSI_TEST_UPGRADE') == '1':
    properties = subprocess.run(['msiinfo', 'export', str(root / 'dist' / previous_name), 'Property'], capture_output=True, text=True, check=True).stdout
    previous_product = next(row.split('\t')[1] for row in properties.splitlines() if row.startswith('ProductCode\t'))
    result = subprocess.run(['wine', 'reg', 'query', 'HKLM\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\' + previous_product], capture_output=True, text=True, timeout=30)
    assert result.returncode != 0, 'Registrazione vecchio installer non rimossa'
executable = r'C:\Program Files\Fieldbus Toolkit\Fieldbus-Toolkit.exe'
# Removing the shortcut and repairing must restore it for every user.
public_link.unlink()
wine('msiexec', '/i', msi, '/qn', 'REINSTALL=ALL', 'REINSTALLMODE=amus')
assert public_link.is_file(), 'Riparazione non ricrea il collegamento desktop'
result = wine(executable, '--self-test')
assert wine(executable, '--version').stdout.strip() == __version__
assert 'self-test OK' in result.stdout, result.stdout

listener = socket.socket()
listener.bind(('127.0.0.1', 0))
listener.listen()
listener.settimeout(10)
frames = []
def respond():
    conn, _ = listener.accept()
    with conn:
        packet = conn.recv(1024)
        frames.append(packet)
        payload = struct.pack('>HHH', 10, 11, 12)
        pdu = bytes([3, len(payload)]) + payload
        conn.sendall(packet[:4] + struct.pack('>H', len(pdu) + 1) + packet[6:7] + pdu)
thread = threading.Thread(target=respond)
thread.start()
try:
    config = dict(driver='modbus-generic', transport='tcp', host='127.0.0.1',
                  port=listener.getsockname()[1], units='7', registers='10:3', timeout_ms=1000)
    result = wine(executable, '--worker', input=json.dumps(config))
    events = [json.loads(line) for line in result.stdout.splitlines()]
    rows = [e for e in events if e['kind'] == 'result']
    assert len(rows) == 1 and not rows[0]['error'], events
    assert [r['value'] for r in rows[0]['registers']] == [10, 11, 12], rows
    assert frames[0][6:8] == bytes([7,3]), frames
finally:
    thread.join(12)
    listener.close()
wine('msiexec', '/x', msi, '/qn', '/L*v', r'Z:\work\build\msi-uninstall.log')
assert not (install / 'Fieldbus-Toolkit.exe').exists(), 'Eseguibile non rimosso'
assert not any(link.exists() for link in links), 'Collegamento non rimosso'
assert not any((install / p.relative_to(payload)).exists() for p in files), 'File del pacchetto non rimossi'
print(f'MSI OK: installazione, {len(files)} file senza residui e hash, menu Start e desktop, self-test, lettura Modbus TCP, disinstallazione; upgrade=' + os.environ.get('MSI_TEST_UPGRADE', '0'))
