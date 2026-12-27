#!/bin/sh
# Builds JX11 Control and installs it in the applications folder, in a folder of its own with
# its launcher and icon. Also puts the launcher in the applications menu, and restarts the
# background service if one is running so the new build is the one in use.
# Usage: ./build.sh [applications folder]
#   default: $APPLICATIONS_DIR, else /mnt/109313D2109313D2/applications
# Needs cargo, rsvg-convert and appimagetool (see packaging/build-appimage.sh).
set -e
cd "$(dirname "$0")"
apps=${1:-${APPLICATIONS_DIR:-/mnt/109313D2109313D2/applications}}
dest="$apps/jx11-control"
app="$dest/JX11-Control.AppImage"

sh packaging/build-appimage.sh "$dest"
cp assets/icon.svg "$dest/jx11-control.svg"
cat > "$dest/jx11-control.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=JX11 Control
GenericName=Ring Remote Settings
Comment=Customise and manage the JX-11 Bluetooth ring
Exec="$app"
Icon=$dest/jx11-control.svg
Terminal=false
Categories=Settings;HardwareSettings;
Keywords=ring;remote;bluetooth;scroll;remap;buttons;
StartupWMClass=jx11-control
EOF

menu="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
mkdir -p "$menu"
cp "$dest/jx11-control.desktop" "$menu/jx11-control.desktop"
update-desktop-database "$menu" 2>/dev/null || true

if "$app" status >/dev/null 2>&1; then
    "$app" restart
    echo "Restarted the background service."
fi
echo "Installed in $dest"
