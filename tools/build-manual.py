"""Build the user manual (self-contained HTML and A4 PDF) with real screenshots.

Runs in the Playwright container against the release binary and a local Modbus
TCP simulator on 127.0.0.1: no adapters, devices or network are involved.

    python3 tools/build-manual.py BINARY OUTPUT_FOLDER
"""
import base64
import json
import os
import pathlib
import re
import socket
import socketserver
import struct
import subprocess
import sys
import tempfile
import threading

from playwright.sync_api import expect, sync_playwright

ROOT = pathlib.Path(__file__).resolve().parents[1]
SOURCE = ROOT / 'docs' / 'manuale' / 'manual.html'
CATALOGS = ROOT / 'docs' / 'manuale' / 'i18n'  # one catalog per language; it.json is complete


class Device(socketserver.BaseRequestHandler):
    """Modbus TCP simulator: units 1 and 2 answer, unit 3 answers exception 2."""

    def handle(self):
        while True:
            head = self.request.recv(7)
            if len(head) < 7:
                return
            transaction, protocol, length, unit = struct.unpack('>HHHB', head)
            body = self.request.recv(length - 1)
            function, address, count = struct.unpack('>BHH', body[:5])
            if unit == 3:
                pdu = bytes([function | 0x80, 2])
            elif function in (1, 2):
                data = bytes((address + index) & 0xFF for index in range((count + 7) // 8))
                pdu = bytes([function, len(data)]) + data
            else:
                data = b''.join(struct.pack('>H', (unit * 1000 + address + index) & 0xFFFF) for index in range(count))
                pdu = bytes([function, len(data)]) + data
            self.request.sendall(struct.pack('>HHHB', transaction, protocol, len(pdu) + 1, unit) + pdu)


def data_uri(path, kind):
    return f'data:{kind};base64,' + base64.b64encode(pathlib.Path(path).read_bytes()).decode()


def screenshots(browser, url, code, port, output):
    """Run a real test against the simulator with the interface in language `code`."""
    context = browser.new_context(viewport={'width': 1360, 'height': 900}, device_scale_factor=2)
    context.add_init_script(f"localStorage.setItem('fieldbus-lang', {json.dumps(code)})")
    page = context.new_page()
    page.goto(url)
    expect(page.locator('#driver option[value="modbus-generic"]')).to_have_count(1)
    shots = {}

    def shot(name, locator):
        path = output / f'{name}.png'
        locator.screenshot(path=str(path), animations='disabled')
        shots[name] = data_uri(path, 'image/png')

    page.locator('#firm').select_option('')
    page.locator('#driver').select_option('modbus-generic')
    page.locator('#transport').select_option('tcp')
    page.locator('#host').fill('127.0.0.1')
    page.locator('#port').fill(str(port))
    page.locator('#units').fill('1-3')
    page.locator('details').first.locator('summary').click()
    page.locator('#registers').fill('0:8')
    page.locator('#profileName').fill('TCP 1502')
    page.locator('#save').click()
    expect(page.locator('#status')).to_have_class(re.compile('success'))
    shot('configurazione', page.locator('#configCard'))
    page.locator('details').first.locator('summary').click()
    page.locator('#start').click()
    expect(page.locator('#start')).to_be_enabled(timeout=30000)
    expect(page.locator('#results tr')).to_have_count(3)
    page.wait_for_timeout(600)
    shot('panoramica', page.locator('main'))
    shot('risultati', page.locator('#resultsCard'))
    page.locator('#results tr').nth(0).click()
    expect(page.locator('#help')).to_be_visible()
    shot('dettaglio', page.locator('#help'))
    page.locator('#closeHelp').click()
    page.locator('#results tr').nth(2).click()
    shot('diagnostica', page.locator('#help'))
    page.locator('#closeHelp').click()
    page.locator('#showTrace').click()
    shot('traccia', page.locator('#traceDialog'))
    page.locator('#closeTrace').click()
    page.locator('#updateMaps').click()
    shot('mappe', page.locator('#mapsDialog'))
    page.locator('#closeMaps').click()
    context.close()
    return shots


def main():
    binary, output = sys.argv[1], pathlib.Path(sys.argv[2])
    output.mkdir(parents=True, exist_ok=True)
    version = (ROOT / 'fieldbus_toolkit' / '__init__.py').read_text()
    version = re.search(r"__version__\s*=\s*['\"]([^'\"]+)", version).group(1)
    socketserver.ThreadingTCPServer.allow_reuse_address = True
    try:
        server = socketserver.ThreadingTCPServer(('127.0.0.1', 1502), Device)  # the usual simulator port
    except OSError:
        server = socketserver.ThreadingTCPServer(('127.0.0.1', 0), Device)
    server.daemon_threads = True
    threading.Thread(target=server.serve_forever, daemon=True).start()
    languages = sorted(CATALOGS.glob('*.json'), key=lambda path: (path.stem != 'it', path.stem))
    base = json.loads((CATALOGS / 'it.json').read_text())['messages']
    template = SOURCE.read_text().replace('{{CSS}}', (SOURCE.parent / 'manual.css').read_text())
    with tempfile.TemporaryDirectory() as home:
        environment = {**os.environ, 'HOME': home, 'FIELDBUS_MAPS_REPOSITORY': 'http://127.0.0.1:9',
                       'FIELDBUS_RELEASES_REPOSITORY': 'http://127.0.0.1:9'}
        process = subprocess.Popen([binary, '--no-browser'], stdout=subprocess.PIPE, text=True, env=environment)
        try:
            line = process.stdout.readline().strip()
            assert line.startswith('READY '), line
            with sync_playwright() as playwright:
                browser = playwright.chromium.launch(headless=True, args=['--no-sandbox'])
                for catalog_path in languages:
                    catalog = json.loads(catalog_path.read_text())
                    code = catalog['language']['code']
                    shots = screenshots(browser, line[6:], code, server.server_address[1], output)
                    messages = {**base, **catalog['messages']}
                    source = re.sub(r'\{\{t:([^}]+)\}\}', lambda match: messages[match.group(1)], template)
                    source = source.replace('{{LANG}}', code).replace('{{VERSION}}', version)
                    source = source.replace('{{LOGO}}', data_uri(ROOT / 'fieldbus_toolkit/web/studiorizzi-logo.png', 'image/png'))
                    source = source.replace('{{ICON}}', data_uri(ROOT / 'packaging/icon/fieldbus-toolkit.svg', 'image/svg+xml'))
                    source = re.sub(r'\{\{SHOT:([a-z]+)\}\}', lambda match: shots[match.group(1)], source)
                    missing = re.findall(r'\{\{[^}]+\}\}', source)
                    assert not missing, missing
                    html = output / f'Fieldbus-Toolkit-manual-{code}.html'
                    html.write_text(source)
                    title = catalog.get('files', {}).get('title', 'Manual')
                    document = browser.new_page()
                    document.goto(html.as_uri())
                    document.pdf(path=str(html.with_suffix('.pdf')), format='A4', print_background=True,
                                 display_header_footer=True, header_template='<span></span>',
                                 footer_template=f'<div style="width:100%;font:8px system-ui,sans-serif;color:#84959c;padding:0 16mm;display:flex;justify-content:space-between"><span>Fieldbus Toolkit {version} · {title}</span><span><span class="pageNumber"></span> / <span class="totalPages"></span></span></div>',
                                 margin={'top': '16mm', 'bottom': '18mm', 'left': '16mm', 'right': '16mm'})
                    document.close()
                    print(f'Manuale {code}: {html.name}')
                browser.close()
        finally:
            process.terminate()
            process.wait(timeout=10)
            server.shutdown()
    for path in output.glob('*.png'):
        path.unlink()
    print(f'Manuale {version}: {output}')


if __name__ == '__main__':
    main()
