#!/bin/sh
# Builds dist/JX11-Control.AppImage. Needs cargo, rsvg-convert and appimagetool.
# Usage: packaging/build-appimage.sh [folder to copy the result to]
set -e
cd "$(dirname "$0")/.."
tool=${APPIMAGETOOL:-$(command -v appimagetool || ls /mnt/109313D2109313D2/applications/appimagetool/*.AppImage 2>/dev/null | head -1)}
[ -n "$tool" ] || { echo "appimagetool not found; set APPIMAGETOOL to its path" >&2; exit 1; }
# Leave a core free for everything else.
jobs=${JOBS:-$(( $(nproc) > 2 ? $(nproc) / 2 : 1 ))}
cargo build --release -j "$jobs"
dir=target/AppDir
rm -rf "$dir"
mkdir -p "$dir" dist
cp target/release/jx11-control "$dir/AppRun"
cp packaging/jx11-control.desktop "$dir/"
rsvg-convert -w 256 -h 256 assets/icon.svg -o "$dir/jx11-control.png"
ln -s jx11-control.png "$dir/.DirIcon"
ARCH=x86_64 "$tool" --no-appstream "$dir" dist/JX11-Control.AppImage
if [ -n "$1" ]; then
    mkdir -p "$1"
    cp dist/JX11-Control.AppImage "$1/.new"
    mv -f "$1/.new" "$1/JX11-Control.AppImage"
    echo "Copied to $1"
fi
