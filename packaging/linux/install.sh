#!/bin/sh
# Installs Markup for the current user. Set PREFIX to install somewhere else.
set -eu
cd "$(dirname "$0")"
prefix=${PREFIX:-$HOME/.local}
mkdir -p "$prefix/bin" "$prefix/share/applications"
cp bin/markup bin/markup-mcp "$prefix/bin/"
cp -R share/icons "$prefix/share/"
# An absolute path lets the launcher work even when the folder is not on PATH.
sed "s|^Exec=markup|Exec=\"$prefix/bin/markup\"|" share/applications/markup.desktop > "$prefix/share/applications/markup.desktop"
command -v update-desktop-database > /dev/null && update-desktop-database "$prefix/share/applications" || true
command -v gtk-update-icon-cache > /dev/null && gtk-update-icon-cache -q -t "$prefix/share/icons/hicolor" || true
echo "Markup is installed in $prefix"
