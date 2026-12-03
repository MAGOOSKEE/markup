# Releasing Markup

A release has four files, and each is built on its own kind of computer:

| File | Built on |
| :-- | :-- |
| `Markup-<version>-windows-x86_64-setup.exe` and `.zip` | Windows |
| `Markup-<version>-macos-universal.dmg` | macOS |
| `Markup-<version>-linux-x86_64.AppImage` | Linux |
| `SHA256SUMS.txt` | Made when publishing |

The version in the file names is the one in `Cargo.toml`. The tag may add one letter to it, as in
`v0.1.0a`, and the program then shows that as its version. Markup checks each update it downloads
against `SHA256SUMS.txt`.

## The usual way: let GitHub do it

The repository is public, so GitHub builds on its own machines at no cost.

1. Set the new version in `Cargo.toml`. In `CHANGELOG.md`, change the heading `## Unreleased` to
   `## Markup <label>`, where the label is the tag without its `v`. Only that section is published as
   the release notes, and the release fails if no section has the heading.
2. Commit, and push the commit: `git push origin main`. Every push to `main` and every pull request
   also runs the `Build` workflow, which checks formatting, lints, runs the tests and builds all
   three platforms.
3. Tag the commit and push the tag:

   ```sh
   git tag -a v0.1.1 -m "Markup 0.1.1"
   git push origin v0.1.1
   ```

   The `Release` workflow builds Windows, macOS and Linux, makes `SHA256SUMS.txt`, and publishes the
   release. It fails if the tag does not match `Cargo.toml`, or if a package is missing.

## The other way: build on your own computers

This is for when GitHub's builds are not wanted. `scripts/release.sh` builds the packages of the
computer it runs on into `dist`, records which commit they came from, and publishes only when every
platform's packages match the tag and the commit.

1. Commit and push: `git push origin main`.
2. On each kind of computer, build its packages. They can share the project folder, or the files can
   be copied into one `dist` folder afterwards.

   ```sh
   sh scripts/release.sh build v0.1.1
   ```

   This checks formatting, lints and runs the tests first. `--skip-tests` skips that. The tree must
   be committed.

3. On any computer with the GitHub CLI signed in, check and publish:

   ```sh
   sh scripts/release.sh status v0.1.1
   sh scripts/release.sh publish v0.1.1 --dry-run
   sh scripts/release.sh publish v0.1.1
   ```

   Publishing refuses packages that were built for another tag or commit, or that changed after the
   build, so an old file in `dist` is never released by mistake. `--allow-missing` publishes without
   the platforms that were not built. Updates on a missing platform then report that the release has
   no download for it.

What each kind of computer needs:

* **Windows:** Rust, Git Bash, [Inno Setup 6](https://jrsoftware.org/isinfo.php) and 7-Zip.
* **Mac:** Rust with both targets (`rustup target add x86_64-apple-darwin aarch64-apple-darwin`) and
  the Xcode command line tools. Setting `CARGO_TARGET_DIR` to a folder on the Mac itself is much
  faster than building inside a shared folder.
* **Linux:** Rust, `curl`, `desktop-file-utils` and the development packages for Wayland, xkbcommon
  and OpenGL (`libwayland-dev libxkbcommon-dev libgl1-mesa-dev`). Build on an older release, such as
  Ubuntu 22.04, so that the AppImage runs on more systems.
