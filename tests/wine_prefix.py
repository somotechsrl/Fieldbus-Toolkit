"""Prepare the disposable Wine prefix of the Windows checks (shared by all of them)."""
import os
import pathlib
import subprocess

ROOT = pathlib.Path(__file__).resolve().parents[1]


def prepare():
    """Initialise the prefix and add the test-only ProcessPrng provider missing from Wine 8."""
    prefix = pathlib.Path(os.environ['WINEPREFIX'])
    subprocess.run(['wineboot', '-i'], check=True, capture_output=True, timeout=180)
    target = prefix / 'drive_c/windows/system32/bcryptprimitives.dll'
    if not target.exists():
        subprocess.run(['x86_64-w64-mingw32-gcc', '-shared', '-O2', '-Wall', '-Werror',
                        str(ROOT / 'tests/wine-bcryptprimitives.c'), '-o', str(target), '-ladvapi32'], check=True)
