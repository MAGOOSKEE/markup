# Releasing Markup

Releases are built on local computers and published with the GitHub CLI. Nothing on GitHub builds
them, so a release costs no Actions minutes. The workflows in `.github/workflows` only run when
started by hand.

A release has four files, and each needs its own kind of computer:

| File | Built on |
| :-- | :-- |
| `Markup-<version>-windows-x86_64-setup.exe` and `.zip` | Windows |
| `Markup-<version>-macos-universal.dmg` | A Mac |
| `Markup-<version>-linux-x86_64.AppImage` | Linux |
| `SHA256SUMS.txt` | Made when publishing |

The version in the file names is the one in `Cargo.toml`. The tag may add one letter to it, as in
`v0.1.0a`, and the program then shows that as its version.

## Steps

1. Update `CHANGELOG.md`, commit, and push the commit: `git push origin main`.
2. Build the packages. Each computer builds its own into the same `dist` folder, so they can share the
   project folder, or the files can be copied across afterwards.

   ```sh
   sh scripts/release.sh build v0.1.0a
   ```

   This checks formatting, lints and runs the tests first. `--skip-tests` skips that. The tree must
   be committed, because each build records the commit it was made from.

   Packages that no available computer can make are built by GitHub instead. This starts the
   `Cloud build` workflow on the pushed commit, waits for it, and downloads the results into `dist`:

   ```sh
   sh scripts/release.sh cloud v0.1.0a
   ```

   It builds both the macOS and Linux packages. Add `--macos` or `--linux` for just one. This is the
   only step that uses GitHub Actions minutes: a few minutes for Linux, and for macOS about ten times
   the real time, because GitHub counts macOS minutes that way. Tests and lints are not repeated there.

3. On any computer with the GitHub CLI signed in, check and publish:

   ```sh
   sh scripts/release.sh status v0.1.0a
   sh scripts/release.sh publish v0.1.0a --dry-run
   sh scripts/release.sh publish v0.1.0a
   ```

   Publishing refuses packages that were built for another tag or commit, or that changed after the
   build, so an old file in `dist` is never released by mistake. It makes `SHA256SUMS.txt`, creates
   the tag on the pushed commit, and marks the release as the latest one. Markup checks each update
   it downloads against that list.

## What each computer needs

* **Windows:** Rust, Git Bash, [Inno Setup 6](https://jrsoftware.org/isinfo.php) and 7-Zip.
* **Mac:** Rust with both targets (`rustup target add x86_64-apple-darwin aarch64-apple-darwin`) and
  the Xcode command line tools. Setting `CARGO_TARGET_DIR` to a folder on the Mac itself is much
  faster than building inside a shared folder.
* **Linux:** Rust, `curl`, `desktop-file-utils` and the development packages for Wayland, xkbcommon
  and OpenGL (`libwayland-dev libxkbcommon-dev libgl1-mesa-dev`). Build on an older release, such as
  Ubuntu 22.04, so that the AppImage runs on more systems.

Anyone can build a package on a computer of that kind instead of using the cloud step.

`--allow-missing` publishes without the platforms that were not built. Updates on a missing
platform then report that the release has no download for it.
