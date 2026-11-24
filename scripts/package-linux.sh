#!/bin/sh
# Packs a Linux release from binaries that are already built.
set -eu
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
target=${CARGO_TARGET_DIR:-target}
name="Markup-$version-linux-x86_64"
root="dist/$name"
rm -rf "$root"
mkdir -p "$root/bin" "$root/share/applications" "$root/share/icons/hicolor/scalable/apps"
cp "$target/release/markup" "$target/release/markup-mcp" "$root/bin/"
cp packaging/linux/markup.desktop "$root/share/applications/"
cp assets/icons/app.svg "$root/share/icons/hicolor/scalable/apps/markup.svg"
for size in 16 32 48 64 128 256 512; do
  folder="$root/share/icons/hicolor/${size}x${size}/apps"
  mkdir -p "$folder"
  cp "packaging/linux/icons/$size.png" "$folder/markup.png"
done
cp packaging/linux/install.sh README.md LICENSE.md "$root/"
cp -R licenses "$root/"
chmod 755 "$root/install.sh" "$root/bin/markup" "$root/bin/markup-mcp"
tar -C dist -czf "dist/$name.tar.gz" "$name"
rm -rf "$root"
