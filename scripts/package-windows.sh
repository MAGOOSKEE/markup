#!/bin/sh
# Packs a Windows release from binaries that are already built.
set -eu
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
target=${CARGO_TARGET_DIR:-target}
name="Markup-$version-windows-x86_64"
rm -rf "dist/$name"
mkdir -p "dist/$name"
cp "$target/release/markup.exe" "$target/release/markup-mcp.exe" README.md LICENSE.md "dist/$name/"
cp -R licenses "dist/$name/"
(cd dist && 7z a -bso0 "$name.zip" "$name")
rm -rf "dist/$name"
