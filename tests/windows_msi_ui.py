"""Exercise native MSI dialogs via Windows controls; run with embedded Python."""
import ctypes
from ctypes import wintypes
import pathlib
import subprocess
import time
from fieldbus_toolkit import __version__

user32 = ctypes.WinDLL('user32', use_last_error=True)
callback = ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
user32.EnumWindows.argtypes = [callback, wintypes.LPARAM]
user32.EnumChildWindows.argtypes = [wintypes.HWND, callback, wintypes.LPARAM]
user32.IsWindowVisible.argtypes = [wintypes.HWND]
user32.GetWindowTextW.argtypes = [wintypes.HWND, wintypes.LPWSTR, ctypes.c_int]
user32.PostMessageW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]
msi = 'Z:\\work\\dist\\fieldbus-toolkit_' + __version__ + '_windows-x64.msi'
desktop = pathlib.Path(r'C:\users\Public\Desktop\Fieldbus Toolkit.lnk')
executable = pathlib.Path(r'C:\Program Files\Fieldbus Toolkit\Fieldbus-Toolkit.exe')

def visible_controls():
    result = []
    def collect(handle, _):
        if user32.IsWindowVisible(handle):
            text = ctypes.create_unicode_buffer(2048)
            user32.GetWindowTextW(handle, text, len(text))
            if text.value:
                result.append((handle, text.value))
        return True
    def window(handle, _):
        text = ctypes.create_unicode_buffer(2048)
        user32.GetWindowTextW(handle, text, len(text))
        if 'Fieldbus Toolkit' in text.value:
            collect(handle, 0)
            user32.EnumChildWindows(handle, callback(collect), 0)
        return True
    user32.EnumWindows(callback(window), 0)
    return result

def wait_text(text, timeout=60):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        controls = visible_controls()
        if any(value == text for _, value in controls):
            return controls
        time.sleep(.1)
    raise AssertionError((text, visible_controls()))

def click(text):
    controls = wait_text(text)
    handle = next(handle for handle, value in controls if value == text)
    assert user32.PostMessageW(handle, 0x00F5, 0, 0)

def screenshot(name):
    print('SCREENSHOT ' + name, flush=True)
    time.sleep(1)

# Cancellation must show cancellation, without creating the application.
process = subprocess.Popen(['msiexec', '/i', msi])
wait_text('Installa')
click('Annulla')
wait_text('Installazione annullata')
click('Fine')
assert process.wait(timeout=15) == 1602
assert not executable.exists()

# Clean install, explicit completion screen and public desktop shortcut.
process = subprocess.Popen(['msiexec', '/i', msi, '/L*v', r'Z:\work\build\msi-interactive.log'])
wait_text('Installa')
screenshot('welcome')
click('Installa')
wait_text('Installazione completata')
assert desktop.is_file() and executable.is_file()
installed_python = executable.parent / 'runtime/python.exe'
assert subprocess.check_output([str(installed_python), str(executable.parent / 'app/launcher.py'), '--version'], text=True).strip() == __version__
screenshot('complete')
click('Fine')
assert process.wait(timeout=15) == 0

# Reopening the same installer must repair a missing shortcut.
desktop.unlink()
process = subprocess.Popen(['msiexec', '/i', msi])
wait_text('Installa')
click('Installa')
wait_text('Installazione completata')
assert desktop.is_file()
click('Fine')
assert process.wait(timeout=15) == 0

# The uninstaller must not report installation success.
process = subprocess.Popen(['msiexec', '/x', msi])
wait_text('Disinstallazione completata')
assert not desktop.exists() and not executable.exists()
screenshot('removed')
click('Fine')
assert process.wait(timeout=15) == 0
print('INTERACTIVE_MSI_OK: cancellation, install, public desktop, completion, reinstall repair, uninstall', flush=True)
