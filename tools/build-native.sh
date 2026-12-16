#!/bin/sh
set -eu
platform=$1
source=/work
build=$(mktemp -d)
trap 'rm -rf "$build"' EXIT
output=${NATIVE_OUTPUT:-"$source/build/native/$platform"}
mkdir -p "$output"
printf '%s  %s\n' 38b77b96f892d5e81e337ae97b77e8041e3ad58b8aed320fd6badd76c6c96c85 "$source/vendor/yasdi-src.zip" | sha256sum -c - >/dev/null
unzip -qo "$source/vendor/yasdi-src.zip" -d "$build/src"
sed -i 's/memset(e, me->elementsize, 0)/memset(e, 0, me->elementsize)/' "$build/src/core/mempool.c"
sed -i 's/<termio.h>/<termios.h>/' "$build/src/os/os_linux.h"
if [ "$platform" = windows ];then
 python3 - "$build/src" <<'WINPATCH'
import pathlib,re,sys
for path in pathlib.Path(sys.argv[1]).rglob('*'):
 if path.suffix not in ('.h','.c'):continue
 text=path.read_text(errors='replace')
 text=re.sub(r'(#include\s*[<"])([^>"]+)([>"])',lambda m:m[1]+m[2].replace('\\','/')+m[3],text)
 text=text.replace('<dir.h>','<direct.h>')
 text=text.replace('(HANDLE)me->fd =','me->fd =').replace('(HANDLE)priv->fd =','priv->fd =')
 text=text.replace('(int)(me->fd) != HFILE_ERROR','me->fd != INVALID_HANDLE_VALUE')
 path.write_text(text)
WINPATCH
 mkdir -p "$build/bin";ln -sf /usr/bin/x86_64-w64-mingw32-windres "$build/bin/windres";ln -sf /usr/bin/x86_64-w64-mingw32-gcc "$build/bin/gcc";export PATH="$build/bin:$PATH"
 cmake -S "$build/src/projects/generic-cmake" -B "$build/obj" -DCMAKE_SYSTEM_NAME=Windows -DCMAKE_C_COMPILER=x86_64-w64-mingw32-gcc -DCMAKE_RC_COMPILER=x86_64-w64-mingw32-windres -DCMAKE_BUILD_TYPE=MinSizeRel -DCMAKE_C_FLAGS=-fno-strict-aliasing
 cmake --build "$build/obj" -j4
 x86_64-w64-mingw32-gcc -Os -include windows.h "$source/vendor/yasdi_reader.c" -I"$build/src/libs" -I"$build/src/include" -I"$build/src/smalib" -L"$build/obj" -lyasdimaster -lyasdi -o "$output/nowireos-yasdi.exe"
 cp "$build/obj"/*.dll "$output/"
else
 cmake -S "$build/src/projects/generic-cmake" -B "$build/obj" -DCMAKE_BUILD_TYPE=MinSizeRel -DCMAKE_C_FLAGS=-fno-strict-aliasing
 cmake --build "$build/obj" -j4
 gcc -Os "$source/vendor/yasdi_reader.c" -I"$build/src/libs" -I"$build/src/include" -I"$build/src/smalib" -L"$build/obj" -Wl,-rpath,'$ORIGIN' -lyasdimaster -lyasdi -o "$output/nowireos-yasdi"
 cp -L "$build/obj"/libyasdi*.so* "$output/"
fi
cp "$build/src/LICENSE" "$output/YASDI-LICENSE"
