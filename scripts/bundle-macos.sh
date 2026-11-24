#!/bin/sh
# Builds Markup.app. An optional packaging/macos/Markup.icns becomes the app icon.
set -eu
cd "$(dirname "$0")/.."
cargo build --release
target=${CARGO_TARGET_DIR:-target}
app="$target/Markup.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp packaging/macos/Info.plist "$app/Contents/Info.plist"
cp "$target/release/markup" "$target/release/markup-mcp" "$app/Contents/MacOS/"
if [ -f packaging/macos/Markup.icns ]; then
  cp packaging/macos/Markup.icns "$app/Contents/Resources/"
  plutil -insert CFBundleIconFile -string Markup "$app/Contents/Info.plist"
fi
codesign -s - -f "$app/Contents/MacOS/markup-mcp" "$app"
echo "$app"
