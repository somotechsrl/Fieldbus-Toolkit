#!/bin/sh
set -eu
release_version=$(python3 tools/release_version.py)
export CARGO_TARGET_DIR=/work/build/rust-target
cargo build --locked --offline --release
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
base=$stage/deb
export NATIVE_OUTPUT=$base/opt/fieldbus-toolkit/native
sh tools/build-native.sh linux
mkdir -p "$base/DEBIAN" "$base/opt/fieldbus-toolkit" "$base/usr/share/applications" "$base/usr/share/doc/fieldbus-toolkit/vendor" "$base/usr/lib/udev/rules.d"
install -m 644 packaging/72-fieldbus-toolkit-serial.rules "$base/usr/lib/udev/rules.d/"
install -D -m 644 packaging/icon/fieldbus-toolkit.svg "$base/usr/share/icons/hicolor/scalable/apps/fieldbus-toolkit.svg"
install -m 755 packaging/deb-postinst "$base/DEBIAN/postinst"
install -m 755 packaging/deb-postrm "$base/DEBIAN/postrm"
install -m 755 "$CARGO_TARGET_DIR/release/Fieldbus-Toolkit" "$base/opt/fieldbus-toolkit/Fieldbus-Toolkit"
strip "$base/opt/fieldbus-toolkit/Fieldbus-Toolkit"
cp README.md build/manual/Fieldbus-Toolkit-manual-*.html build/manual/Fieldbus-Toolkit-manual-*.pdf "$base/usr/share/doc/fieldbus-toolkit/"
cp vendor/provenance.json vendor/yasdi-src.zip vendor/yasdi_reader.c "$base/usr/share/doc/fieldbus-toolkit/vendor/"
cp tools/build-native.sh "$base/usr/share/doc/fieldbus-toolkit/vendor/"
cat > "$base/DEBIAN/control" <<CONTROL
Package: fieldbus-toolkit
Version: $release_version
Architecture: amd64
Maintainer: Fieldbus Toolkit
Depends: libc6 (>= 2.36), libgcc-s1, xdg-utils
Recommends: udev
Section: electronics
Priority: optional
Description: Local USB/RS485 diagnostics for Aurora, Modbus and other fieldbus drivers
 Standalone read-only tester with local profiles, serial traces and CSV export.
CONTROL
cat > "$base/usr/share/applications/fieldbus-toolkit.desktop" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=Fieldbus Toolkit
Comment=Diagnostica USB/RS485 Aurora e Modbus
Exec=/opt/fieldbus-toolkit/Fieldbus-Toolkit
Icon=fieldbus-toolkit
Terminal=false
Categories=Development;Electronics;
DESKTOP
chmod -R u+rwX,go+rX "$base"
mkdir -p dist
dpkg-deb --root-owner-group --build "$base" "dist/fieldbus-toolkit_${release_version}_amd64.deb"
