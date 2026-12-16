#!/bin/sh
# Render the Windows icon from the single SVG source (run in the Rust container).
set -eu
convert -background none -density 384 packaging/icon/fieldbus-toolkit.svg \
    -define icon:auto-resize=256,64,48,32,24,16 packaging/icon/fieldbus-toolkit.ico
