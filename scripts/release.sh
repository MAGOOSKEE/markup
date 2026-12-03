#!/bin/sh
# Builds packages and publishes releases from local computers. This is the way to release when
# GitHub's own build is not wanted. Normally a pushed tag does all of this on GitHub.
#
#   sh scripts/release.sh build v0.1.0a      builds the packages this computer can make into dist
#   sh scripts/release.sh status v0.1.0a     shows which packages are ready
#   sh scripts/release.sh publish v0.1.0a    publishes a GitHub release from the packages in dist
#
# Windows packages are built on Windows, the macOS disk image on a Mac and the AppImage on Linux.
# The project folder can be shared, so every computer builds into the same dist folder and one
# of them publishes. Options:
#   --dry-run        publish: show what would be published, and change nothing
#   --allow-missing  publish: go ahead even if some platform has no packages
#   --skip-tests     build: skip the format check, lints and tests
#   --dirty          build: allow uncommitted changes. Such packages cannot be published.
set -eu
cd "$(dirname "$0")/.."

# Git on a shared folder needs the first setting. The second makes pushes use the GitHub CLI login,
# because the saved credentials of some computers cannot be used.
export GIT_CONFIG_COUNT=3 GIT_CONFIG_KEY_0=safe.directory GIT_CONFIG_VALUE_0='*' \
  GIT_CONFIG_KEY_1=credential.helper GIT_CONFIG_VALUE_1= \
  GIT_CONFIG_KEY_2=credential.helper GIT_CONFIG_VALUE_2='!gh auth git-credential'

die() {
  echo "$*" >&2
  exit 1
}

command=${1:-}
tag=${2:-}
[ -n "$command" ] && [ -n "$tag" ] || die "Usage: sh scripts/release.sh build|status|publish v0.1.0a [options]"
shift 2
dry=no
allow_missing=no
skip_tests=no
dirty=no
for option in "$@"; do
  case "$option" in
    --dry-run) dry=yes ;;
    --allow-missing) allow_missing=yes ;;
    --skip-tests) skip_tests=yes ;;
    --dirty) dirty=yes ;;
    *) die "Unknown option: $option" ;;
  esac
done

case "$tag" in
  v[0-9]*) ;;
  *) die "The release tag should look like v0.1.0 or v0.1.0a, not $tag." ;;
esac
label=${tag#v}
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
case "$label" in
  "$version" | "$version"[a-z]) ;;
  *) die "The tag $tag does not match the version $version in Cargo.toml. A tag may add one letter, as in v${version}a." ;;
esac
name="Markup-$version"

case "$(uname -s)" in
  MINGW* | MSYS* | CYGWIN*) here=windows ;;
  Darwin) here=macos ;;
  Linux) here=linux ;;
  *) die "This kind of computer is not supported." ;;
esac

files_for() {
  case "$1" in
    windows) echo "$name-windows-x86_64-setup.exe $name-windows-x86_64.zip" ;;
    macos) echo "$name-macos-universal.dmg" ;;
    linux) echo "$name-linux-x86_64.AppImage" ;;
  esac
}

sum() {
  if command -v sha256sum > /dev/null 2>&1; then sha256sum "$1" | cut -d' ' -f1; else shasum -a 256 "$1" | cut -d' ' -f1; fi
}

check_sums() {
  if command -v sha256sum > /dev/null 2>&1; then sha256sum -c "$1" > /dev/null 2>&1; else shasum -a 256 -c "$1" > /dev/null 2>&1; fi
}

build() {
  head=$(git rev-parse HEAD)
  state=clean
  if [ -n "$(git status --porcelain)" ]; then
    [ "$dirty" = yes ] || die "There are uncommitted changes. Commit them first, or add --dirty for a test build that cannot be published."
    state=dirty
  fi
  if [ "$skip_tests" = no ]; then
    cargo fmt --check
    cargo clippy --locked --all-targets -- -D warnings
    cargo test --locked --no-fail-fast
  fi
  mkdir -p dist
  # Old files must never be mistaken for this build.
  for file in $(files_for "$here"); do rm -f "dist/$file"; done
  rm -f "dist/BUILD-$here.txt"
  # The program shows this as its version, and uses it to tell whether an update is newer.
  export MARKUP_RELEASE="$label"
  case "$here" in
    windows)
      cargo build --locked --release
      sh scripts/package-windows.sh
      ;;
    macos) sh scripts/bundle-macos.sh universal dmg ;;
    linux)
      cargo build --locked --release
      sh scripts/package-linux.sh
      ;;
  esac
  {
    echo "release=$label"
    echo "commit=$head"
    echo "state=$state"
    for file in $(files_for "$here"); do
      [ -f "dist/$file" ] || die "The build did not make dist/$file."
      echo "sha256 $(sum "dist/$file") $file"
    done
  } > "dist/BUILD-$here.txt"
  echo "Built for $here: $(files_for "$here")"
}

# Checks the record of one platform's build, and says whether its packages can be used.
ready() {
  record="dist/BUILD-$1.txt"
  [ -f "$record" ] || return 2
  head=$(git rev-parse HEAD)
  grep -q "^release=$label\$" "$record" || return 1
  grep -q "^commit=$head\$" "$record" || return 1
  grep -q "^state=clean\$" "$record" || return 1
  list=$(mktemp)
  awk '/^sha256 /{print $2 "  dist/" $3}' "$record" > "$list"
  if check_sums "$list"; then rm -f "$list"; return 0; fi
  rm -f "$list"
  return 1
}

status() {
  for platform in windows macos linux; do
    result=0
    ready "$platform" || result=$?
    case "$result" in
      0) echo "$platform: ready ($(files_for "$platform"))" ;;
      2) echo "$platform: not built. Run it on a $platform computer: sh scripts/release.sh build $tag" ;;
      *) echo "$platform: built for another release or commit, or changed since. Build it again: sh scripts/release.sh build $tag" ;;
    esac
  done
}

publish() {
  [ "$dirty" = no ] || die "--dirty is only for test builds."
  [ -z "$(git status --porcelain)" ] || die "There are uncommitted changes. Commit and push them first."
  head=$(git rev-parse HEAD)
  remote=$(git ls-remote origin refs/heads/main | cut -f1)
  [ "$head" = "$remote" ] || die "This commit is not on GitHub's main branch yet. Push it first with: git push origin main"
  assets=""
  missing=""
  for platform in windows macos linux; do
    result=0
    ready "$platform" || result=$?
    case "$result" in
      0) for file in $(files_for "$platform"); do assets="$assets dist/$file"; done ;;
      2) missing="$missing $platform" ;;
      *) die "The $platform packages were built for another release or commit, or have changed. Build them again: sh scripts/release.sh build $tag" ;;
    esac
  done
  if [ -n "$missing" ] && [ "$allow_missing" = no ]; then
    die "No packages for:$missing. Build them on those computers with: sh scripts/release.sh build $tag. Or add --allow-missing to publish without them."
  fi
  # Markup checks every download against this list before it installs an update.
  sums=dist/SHA256SUMS.txt
  : > "$sums"
  for asset in $assets; do
    echo "$(sum "$asset")  $(basename "$asset")" >> "$sums"
  done
  if gh release view "$tag" > /dev/null 2>&1; then die "A release named $tag already exists on GitHub."; fi
  # The notes are the part of the changelog under the heading for this release.
  notes=$(mktemp)
  awk -v heading="## Markup $label" '$0 == heading { show = 1; print; next } /^## / { show = 0 } show' CHANGELOG.md > "$notes"
  [ -s "$notes" ] || die "CHANGELOG.md has no section headed '## Markup $label'."

  echo "Release $tag (Markup $label) from commit $head"
  cat "$sums"
  [ -z "$missing" ] || echo "Left out, as allowed:$missing"
  if [ "$dry" = yes ]; then
    echo "Dry run, so nothing was published."
    return 0
  fi
  # shellcheck disable=SC2086
  gh release create "$tag" $assets "$sums" --target "$head" --title "Markup $label" --notes-file "$notes" --latest
  git fetch --tags --quiet 2> /dev/null || true
  gh release view "$tag" --json url,isPrerelease,assets --jq '"Published: \(.url)", (.assets[] | "  \(.name) \(.size) bytes")'
}

case "$command" in
  build) build ;;
  status) status ;;
  publish) publish ;;
  *) die "Unknown command: $command" ;;
esac
