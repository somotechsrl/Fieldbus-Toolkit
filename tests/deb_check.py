"""Check the built DEB and its udev lifecycle without accessing host devices."""
import os
import pathlib
import runpy
import subprocess
import tempfile

root = pathlib.Path('/work')
version = runpy.run_path(str(root / 'fieldbus_toolkit/__init__.py'))['__version__']
package = root / 'dist' / f'fieldbus-toolkit_{version}_amd64.deb'
with tempfile.TemporaryDirectory() as folder:
    base = pathlib.Path(folder)
    control, payload = base / 'control', base / 'payload'
    subprocess.run(['dpkg-deb', '-e', str(package), str(control)], check=True)
    subprocess.run(['dpkg-deb', '-x', str(package), str(payload)], check=True)
    rule = pathlib.Path('usr/lib/udev/rules.d/72-fieldbus-toolkit-serial.rules')
    assert (payload / rule).read_bytes() == (root / 'packaging' / rule.name).read_bytes()
    commands = base / 'bin'
    commands.mkdir()
    log = base / 'udev.log'
    mock = commands / 'udevadm'
    mock.write_text('#!/bin/sh\nprintf "%s\\n" "$*" >> "$UDEV_TEST_LOG"\n'
                    'if [ "$1" = control ]; then exit "${UDEV_TEST_OFFLINE:-0}"; fi\n')
    mock.chmod(0o755)
    env = dict(os.environ, PATH=str(commands) + ':' + os.environ['PATH'], UDEV_TEST_LOG=str(log))

    def invoke(script, argument, offline='0'):
        log.write_text('')
        subprocess.run([str(control / script), argument], check=True,
                       env=dict(env, UDEV_TEST_OFFLINE=offline))
        return log.read_text().splitlines()

    assert invoke('postinst', 'configure') == [
        'control --reload-rules',
        'trigger --action=change --subsystem-match=tty --sysname-match=ttyUSB* --sysname-match=ttyACM*',
        'settle --timeout=10',
    ]
    assert invoke('postinst', 'configure', offline='1') == ['control --reload-rules']
    assert invoke('postinst', 'abort-upgrade') == []
    for action in ('remove', 'purge'):
        assert invoke('postrm', action) == ['control --reload-rules']
        assert invoke('postrm', action, offline='1') == ['control --reload-rules']
    assert invoke('postrm', 'upgrade') == []
    assert invoke('postrm', 'failed-upgrade') == []
    icon = payload / 'usr/share/icons/hicolor/scalable/apps/fieldbus-toolkit.svg'
    assert icon.read_bytes() == (root / 'packaging/icon/fieldbus-toolkit.svg').read_bytes()
    assert 'Icon=fieldbus-toolkit\n' in (payload / 'usr/share/applications/fieldbus-toolkit.desktop').read_text()
    application = payload / 'opt/fieldbus-toolkit'
    assert sorted(p.name for p in application.iterdir()) == ['Fieldbus-Toolkit', 'native'], list(application.iterdir())
    assert (application / 'native/nowireos-yasdi').is_file() and list((application / 'native').glob('libyasdi*.so*'))
    assert not list(payload.rglob('*.py')) and not list(payload.rglob('python*')), 'runtime Python nel pacchetto'
    version_output = subprocess.run([str(application / 'Fieldbus-Toolkit'), '--version'], capture_output=True, text=True, check=True)
    assert version_output.stdout.strip() == version, version_output.stdout
    subprocess.run([str(payload / 'opt/fieldbus-toolkit/Fieldbus-Toolkit'), '--self-test'],
                   check=True, env=dict(os.environ, XDG_DATA_HOME=str(base / 'data')))
print('DEB OK: native binary only, version, packaged rule, connected/offline udev lifecycle, upgrade/removal hooks, bundled self-test')
