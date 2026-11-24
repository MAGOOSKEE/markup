#!/bin/sh
# Builds Markup.app. Pass "universal" to support both Intel and Apple silicon,
# and "dmg" to also pack a disk image into dist.
set -eu
cd "$(dirname "$0")/.."
export MACOSX_DEPLOYMENT_TARGET=11.0
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
target=${CARGO_TARGET_DIR:-target}
app="$target/Markup.app"
universal=no
dmg=no
for option in "$@"; do
  case "$option" in
    universal) universal=yes ;;
    dmg) dmg=yes ;;
    *) echo "Unknown option: $option"; exit 1 ;;
  esac
done

rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp packaging/macos/Info.plist "$app/Contents/Info.plist"
plutil -replace CFBundleShortVersionString -string "$version" "$app/Contents/Info.plist"
cp packaging/macos/Markup.icns LICENSE.md "$app/Contents/Resources/"
cp -R licenses "$app/Contents/Resources/"
if [ "$universal" = yes ]; then
  for arch in x86_64 aarch64; do
    cargo build --locked --release --target "$arch-apple-darwin"
  done
  for name in markup markup-mcp; do
    lipo -create "$target/x86_64-apple-darwin/release/$name" "$target/aarch64-apple-darwin/release/$name" \
      -output "$app/Contents/MacOS/$name"
  done
else
  cargo build --locked --release
  cp "$target/release/markup" "$target/release/markup-mcp" "$app/Contents/MacOS/"
fi
codesign -s - -f "$app/Contents/MacOS/markup-mcp"
codesign -s - -f "$app"
echo "$app"

if [ "$dmg" = yes ]; then
  stage=$(mktemp -d)
  cp -R "$app" "$stage/"
  ln -s /Applications "$stage/Applications"
  mkdir -p dist
  image="dist/Markup-$version-macos-universal.dmg"
  hdiutil create -quiet -ov -fs HFS+ -volname Markup -srcfolder "$stage" -format UDZO "$image"
  rm -rf "$stage"
  echo "$image"
fi
