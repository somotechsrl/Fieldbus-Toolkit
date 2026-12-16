"""The Windows build under Wine: API, SQLite, a real Windows worker, deadline and shutdown."""
import json, pathlib, socket, struct, subprocess, threading, time, urllib.error, urllib.request
from wine_prefix import prepare

prepare()

root = pathlib.Path('/work')
executable = root / 'build/rust-windows/Fieldbus-Toolkit/Fieldbus-Toolkit.exe'
server = subprocess.Popen(['wine', str(executable), '--no-browser', '--store', r'C:\fieldbus-check\profiles.sqlite3'],
                          stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
try:
    line = server.stdout.readline().strip()
    assert line.startswith('READY '), line
    url, token = line[6:].split('/#')

    def api(path, body=None, authenticated=True):
        headers = {'X-Toolkit-Token': token if authenticated else 'bad'}
        if body is not None:
            headers['Content-Type'] = 'application/json'
        request = urllib.request.Request(url + '/api/' + path, data=json.dumps(body).encode() if body is not None else None, headers=headers)
        with urllib.request.urlopen(request, timeout=20) as result:
            return json.load(result)

    assert len(api('catalog')['drivers']) >= 60
    assert 'ports' in api('ports')
    try:
        api('profiles', authenticated=False)
        raise AssertionError('Unauthenticated API accepted')
    except urllib.error.HTTPError as error:
        assert error.code == 403
    profile = api('save', {'name': 'Windows smoke', 'config': {'driver': 'aurora-proprietary', 'device': 'COM12', 'units': '1-3,13'}})['id']
    assert api(f'profile?id={profile}')['units'] == '1,2,3,13'

    def run(config, respond):
        listener = socket.socket()
        listener.bind(('127.0.0.1', 0))
        listener.listen()
        thread = threading.Thread(target=respond, args=(listener,))
        thread.start()
        started = time.monotonic()
        api('start', dict(config, driver='modbus-generic', transport='tcp', host='127.0.0.1', port=listener.getsockname()[1]))
        while (state := api('state'))['state'] == 'running':
            assert time.monotonic() - started < 20, state
            time.sleep(.1)
        thread.join(10)
        listener.close()
        return state, time.monotonic() - started

    def answer(listener):
        # The worker opens one connection per address.
        for _ in range(2):
            connection, _ = listener.accept()
            with connection:
                data = connection.recv(1024)
                pdu = bytes((3, 4)) + struct.pack('>HH', 123, 456)
                connection.sendall(data[:4] + struct.pack('>H', len(pdu) + 1) + data[6:7] + pdu)

    state, _ = run({'units': '1-2', 'registers': '10:2', 'budget_s': 15}, answer)
    rows = [event for event in state['events'] if event['kind'] == 'result']
    assert state['state'] == 'done' and [[r['value'] for r in row['registers']] for row in rows] == [[123, 456]] * 2, state

    def silent(listener):
        connection, _ = listener.accept()
        with connection:
            connection.settimeout(8)
            try:
                while connection.recv(1024):
                    pass
            except OSError:
                pass

    state, elapsed = run({'units': '1', 'registers': '0:1', 'timeout_ms': 10000, 'budget_s': 1}, silent)
    assert state['state'] == 'timeout' and elapsed < 8, (state, elapsed)
    api('shutdown', {})
    server.wait(timeout=15)
    print('WINDOWS_CHECK_OK: SQLite profiles, adapter enumeration, API authorization, TCP worker on two addresses, deadline, shutdown')
finally:
    if server.poll() is None:
        server.terminate()
        server.wait(timeout=5)
