#!/bin/sh
# Packs a Linux AppImage from binaries that are already built.
# It needs curl and sha256sum. The two tools that build an AppImage are fetched once, from fixed
# release addresses, and are refused unless they match the checksums written below.
set -eu
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
target=${CARGO_TARGET_DIR:-target}
name="Markup-$version-linux-x86_64"
tools=${APPIMAGE_TOOLS:-${TMPDIR:-/tmp}/markup-appimage-tools}
mkdir -p "$tools" dist

fetch() {
  # address, checksum, file
  [ -f "$3" ] || curl -fsSL --retry 3 -o "$3" "$1"
  echo "$2  $3" | sha256sum -c - > /dev/null || { rm -f "$3"; echo "The file from $1 did not match its checksum." >&2; exit 1; }
}
fetch https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage \
  ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0 "$tools/appimagetool"
fetch https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64 \
  2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d "$tools/runtime"
chmod 755 "$tools/appimagetool"

dir="dist/$name.AppDir"
rm -rf "$dir"
mkdir -p "$dir/usr/bin" "$dir/usr/share/licenses/markup"
cp "$target/release/markup" "$target/release/markup-mcp" "$dir/usr/bin/"
cp packaging/linux/markup.desktop "$dir/markup.desktop"
cp packaging/linux/icons/256.png "$dir/markup.png"
cp packaging/linux/icons/256.png "$dir/.DirIcon"
cp README.md LICENSE.md "$dir/usr/share/licenses/markup/"
cp -R licenses/. "$dir/usr/share/licenses/markup/"
# Running the file with --mcp starts the AI server that is packed inside it.
cat > "$dir/AppRun" << 'EOF'
#!/bin/sh
here=$(dirname "$(readlink -f "$0")")
if [ "${1:-}" = "--mcp" ]; then
  shift
  exec "$here/usr/bin/markup-mcp" "$@"
fi
exec "$here/usr/bin/markup" "$@"
EOF
chmod 755 "$dir/AppRun" "$dir/usr/bin/markup" "$dir/usr/bin/markup-mcp"

rm -f "dist/$name.AppImage"
ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 "$tools/appimagetool" --runtime-file "$tools/runtime" "$dir" "dist/$name.AppImage"
rm -rf "$dir"
echo "dist/$name.AppImage"
