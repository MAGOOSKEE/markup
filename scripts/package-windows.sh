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

# The installer needs Inno Setup. GitHub's Windows images have it, and so do many desktops.
iscc=$(command -v iscc || command -v ISCC || true)
if [ -z "$iscc" ]; then
  for dir in "${LOCALAPPDATA:-}/Programs/Inno Setup 6" "/c/Program Files (x86)/Inno Setup 6" "/c/Program Files/Inno Setup 6"; do
    if [ -f "$dir/ISCC.exe" ]; then
      iscc="$dir/ISCC.exe"
      break
    fi
  done
fi
if [ -z "$iscc" ]; then
  echo "Inno Setup was not found, so only the zip was made." >&2
  exit 0
fi
# Inno Setup wants a Windows style path to the build folder. The switches use dashes
# because a shell can mistake a leading slash for a path.
build=$(cd "$target/release" && { pwd -W 2>/dev/null || pwd; })
# The label may carry a letter, as in 0.1.0a. Windows version numbers and file names stay numeric.
label=${MARKUP_RELEASE:-$version}
(cd packaging/windows && "$iscc" -Qp "-DAppVersion=$label" "-DNumericVersion=$version" "-DBuildDir=$build" Markup.iss)
