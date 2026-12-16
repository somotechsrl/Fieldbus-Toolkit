"""Packaged binary from the DEB, through an enumerated virtual USB node (needs root in a container)."""
import json, os, pathlib, pty, runpy, select, struct, subprocess, tempfile, threading, time, urllib.request

root = pathlib.Path('/work')
version = runpy.run_path(str(root / 'fieldbus_toolkit/__init__.py'))['__version__']


def crc16(data):
    crc = 0xffff
    for byte in data:
        crc ^= byte
        for _ in range(8):
            crc = (crc >> 1) ^ 0xa001 if crc & 1 else crc >> 1
    return crc


folder = tempfile.TemporaryDirectory()
subprocess.run(['dpkg-deb', '-x', str(root / 'dist' / f'fieldbus-toolkit_{version}_amd64.deb'), folder.name], check=True)
binary = pathlib.Path(folder.name) / 'opt/fieldbus-toolkit/Fieldbus-Toolkit'
master, slave = pty.openpty()
node = pathlib.Path('/dev/ttyUSB98')
node.symlink_to(os.ttyname(slave))
stop = threading.Event()


def emulator():
    buffer = b''
    while not stop.is_set():
        if not select.select([master], [], [], .02)[0]:
            continue
        buffer += os.read(master, 4096)
        while len(buffer) >= 8:
            packet, buffer = buffer[:8], buffer[8:]
            unit, function, address, count = struct.unpack('>BBHH', packet[:6])
            if unit == 3:
                continue  # A silent address: the summary must report it as an error.
            body = bytes((unit, function, count * 2)) + b''.join(struct.pack('>H', address + i) for i in range(count))
            os.write(master, body + struct.pack('<H', crc16(body)))


thread = threading.Thread(target=emulator)
thread.start()
process = subprocess.Popen([str(binary), '--no-browser', '--store', folder.name + '/p.sqlite3'], stdout=subprocess.PIPE, text=True)
try:
    url, token = process.stdout.readline().strip()[6:].split('/#')

    def api(path, body=None):
        headers = {'X-Toolkit-Token': token}
        if body is not None:
            headers['Content-Type'] = 'application/json'
        request = urllib.request.Request(url + '/api/' + path, data=json.dumps(body).encode() if body is not None else None, headers=headers)
        with urllib.request.urlopen(request, timeout=8) as response:
            return json.load(response)

    port = next(p for p in api('ports')['ports'] if p['device'] == str(node))
    assert port['token']
    api('start', dict(driver='modbus-generic', device=str(node), units='1-4', registers='10:3 20:2', timeout_ms=200,
                      adapter_token=port['token'], adapter_fingerprint=port['fingerprint'], budget_s=10))
    for _ in range(100):
        data = api('state')
        if data['state'] != 'running':
            break
        time.sleep(.1)
    rows = [e for e in data['events'] if e['kind'] == 'result']
    assert [r['unit'] for r in rows] == [1, 2, 3, 4], data
    assert [bool(r['error']) for r in rows] == [False, False, True, False], rows
    assert data['state'] == 'error' and all(len(r['registers']) == 5 for r in rows if not r['error'])
    api('shutdown', {})
    process.wait(timeout=5)
    print('DEB_USB_OK: packaged binary, adapter identity, RTU on four addresses (one silent), two blocks, clean shutdown')
finally:
    if process.poll() is None:
        process.terminate()
        process.wait(timeout=5)
    stop.set()
    thread.join(2)
    node.unlink()
    os.close(master)
    os.close(slave)
    folder.cleanup()
