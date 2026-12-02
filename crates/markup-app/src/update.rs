//! Finding, downloading and installing new versions from this project's GitHub releases.
//!
//! Only this project's own release files are used, over HTTPS. A download is installed only
//! when its SHA-256 matches the checksum list published with the same release.

use crate::settings::Settings;
use eframe::egui;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The version people see. Release builds are given a label such as 0.1.0a by the build,
/// because Cargo only accepts plain numbers in the package version.
pub const RELEASE: &str = match option_env!("MARKUP_RELEASE") {
    Some(label) if !label.is_empty() => label,
    _ => env!("CARGO_PKG_VERSION"),
};

const API: &str = "https://api.github.com/repos/MAGOOSKEE/markup/releases/latest";
const DOWNLOADS: &str = "https://github.com/MAGOOSKEE/markup/releases/download/";
const PROJECT: &str = "https://github.com/MAGOOSKEE/markup/";
pub const PAGE: &str = "https://github.com/MAGOOSKEE/markup/releases/latest";
const SUMS: &str = "SHA256SUMS.txt";
/// How long to wait before asking again.
const EVERY: Duration = Duration::from_secs(6 * 60 * 60);

#[derive(Clone, Debug, PartialEq)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    /// The tag without its leading v, such as 0.1.0a.
    pub version: String,
    pub notes: String,
    page: String,
    pub assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct ApiRelease {
    tag_name: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    assets: Vec<ApiAsset>,
}

#[derive(Deserialize)]
struct ApiAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

pub fn parse_release(json: &str) -> Result<Release, String> {
    let r: ApiRelease =
        serde_json::from_str(json).map_err(|e| format!("The release information could not be read: {e}"))?;
    let assets =
        r.assets.into_iter().map(|a| Asset { name: a.name, url: a.browser_download_url, size: a.size }).collect();
    Ok(Release {
        version: r.tag_name.trim_start_matches('v').to_owned(),
        notes: r.body.unwrap_or_default(),
        page: r.html_url,
        assets,
    })
}

impl Release {
    /// The release page, or the project's releases page if the address is not one of ours.
    pub fn page_url(&self) -> &str {
        if self.page.starts_with(PROJECT) { &self.page } else { PAGE }
    }

    fn asset_for(&self, kind: &Kind) -> Option<&Asset> {
        let suffix = kind.suffix()?;
        self.assets.iter().find(|a| a.name.starts_with("Markup-") && a.name.ends_with(suffix))
    }

    fn sums(&self) -> Option<&Asset> {
        self.assets.iter().find(|a| a.name == SUMS)
    }
}

/// Numbers, and an optional letter that makes a release come after the plain number.
fn parse_version(text: &str) -> Option<(u64, u64, u64, u32)> {
    let text = text.trim().trim_start_matches('v');
    let (numbers, letter) = match text.chars().last() {
        Some(c) if c.is_ascii_lowercase() => (&text[..text.len() - 1], c as u32 - 'a' as u32 + 1),
        _ => (text, 0),
    };
    let mut parts = numbers.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    parts.next().is_none().then_some((major, minor, patch, letter))
}

/// Whether `candidate` is a later version than `current`. Anything unreadable is not.
pub fn is_newer(current: &str, candidate: &str) -> bool {
    match (parse_version(current), parse_version(candidate)) {
        (Some(a), Some(b)) => b > a,
        _ => false,
    }
}

/// The checksum listed for a file in the output of `sha256sum`.
pub fn expected_hash(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let (hash, file) = line.split_once(char::is_whitespace)?;
        let file = file.trim_start().trim_start_matches('*');
        let hex = hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit());
        (hex && file == name).then(|| hash.to_ascii_lowercase())
    })
}

fn hex(bytes: impl AsRef<[u8]>) -> String {
    bytes.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

/// How this copy of the program can be replaced.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// Installed with the setup program, for one user.
    Windows,
    /// Running from a Markup.app that can be replaced.
    Mac { bundle: PathBuf },
    /// Running from an AppImage file that can be replaced.
    AppImage { file: PathBuf },
    /// Anything else. The new version is shown and its download page can be opened.
    Manual,
}

/// Whether files can be made in a folder, which replacing something in it needs.
fn writable(dir: Option<&Path>) -> bool {
    let Some(dir) = dir else { return false };
    let probe = dir.join(format!(".markup-write-test-{}", std::process::id()));
    let ok = std::fs::write(&probe, b"").is_ok();
    let _ = std::fs::remove_file(probe);
    ok
}

impl Kind {
    pub fn detect() -> Self {
        let Ok(exe) = std::env::current_exe() else { return Kind::Manual };
        if cfg!(windows) {
            let setup = exe.parent().is_some_and(|d| d.join("unins000.exe").is_file());
            let machine_wide = ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"]
                .iter()
                .filter_map(std::env::var_os)
                .any(|dir| exe.starts_with(dir));
            return if setup && !machine_wide { Kind::Windows } else { Kind::Manual };
        }
        if cfg!(target_os = "macos") {
            // The program is Markup.app/Contents/MacOS/markup.
            return match exe.ancestors().nth(3) {
                Some(bundle) if bundle.extension().is_some_and(|e| e == "app") && writable(bundle.parent()) => {
                    Kind::Mac { bundle: bundle.to_owned() }
                }
                _ => Kind::Manual,
            };
        }
        if cfg!(target_os = "linux") && std::env::consts::ARCH == "x86_64" {
            let file = std::env::var_os("APPIMAGE").map(PathBuf::from);
            if let Some(file) = file.filter(|f| f.is_file() && writable(f.parent())) {
                return Kind::AppImage { file };
            }
        }
        Kind::Manual
    }

    fn suffix(&self) -> Option<&'static str> {
        match self {
            Kind::Windows => Some("-windows-x86_64-setup.exe"),
            Kind::Mac { .. } => Some("-macos-universal.dmg"),
            Kind::AppImage { .. } => Some("-linux-x86_64.AppImage"),
            Kind::Manual => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Idle,
    Checking,
    UpToDate,
    Available(Release),
    Downloading { release: Release, got: u64, total: u64 },
    Ready { release: Release, file: PathBuf },
    Failed(String),
}

enum Msg {
    Checked { result: Result<Option<Release>, String>, manual: bool },
    Progress(u64, u64),
    Downloaded(Result<PathBuf, String>),
}

pub struct Updater {
    kind: Kind,
    pub state: State,
    /// Whether the notification is showing.
    pub card_open: bool,
    /// Set when the program is closing to install an update. `true` starts it again afterwards.
    pub install_on_exit: Option<bool>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    busy: bool,
    attempted: Option<Instant>,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Leftovers of an earlier download are of no use once the program has started again.
fn tidy(kind: &Kind) {
    let _ = std::fs::remove_dir_all(std::env::temp_dir().join("Markup-update"));
    if let Kind::AppImage { file } = kind
        && let (Some(dir), Some(name)) = (file.parent(), file.file_name())
    {
        let _ = std::fs::remove_file(dir.join(format!(".{}.update", name.to_string_lossy())));
    }
}

impl Default for Updater {
    fn default() -> Self {
        Self::new()
    }
}

impl Updater {
    pub fn new() -> Self {
        let kind = if cfg!(test) { Kind::Manual } else { Kind::detect() };
        if !cfg!(test) {
            tidy(&kind);
        }
        let (tx, rx) = channel();
        Self { kind, state: State::Idle, card_open: false, install_on_exit: None, tx, rx, busy: false, attempted: None }
    }

    /// Whether this copy can replace itself. Otherwise it only points to the download page.
    pub fn can_install(&self) -> bool {
        self.kind != Kind::Manual
    }

    #[cfg(test)]
    pub fn set_kind(&mut self, kind: Kind) {
        self.kind = kind;
    }

    #[cfg(test)]
    pub fn found(&mut self, release: Release) {
        self.state = State::Available(release);
        self.card_open = true;
    }

    /// Whether it is time for an automatic check.
    pub fn due(&self, settings: &Settings) -> bool {
        let quiet = matches!(self.state, State::Idle | State::UpToDate | State::Failed(_));
        let waited = self.attempted.is_none_or(|t| t.elapsed() >= EVERY);
        settings.check_updates
            && quiet
            && !self.busy
            && waited
            && now().saturating_sub(settings.last_check) >= EVERY.as_secs()
    }

    /// Asks the server for the latest release. A manual check always reports back.
    pub fn check(&mut self, ctx: &egui::Context, manual: bool) {
        self.attempted = Some(Instant::now());
        if manual {
            self.card_open = true;
            if matches!(self.state, State::Available(_) | State::Downloading { .. } | State::Ready { .. }) {
                return;
            }
        }
        // Tests never reach the network.
        if cfg!(test) || self.busy {
            return;
        }
        self.busy = true;
        if manual {
            self.state = State::Checking;
        }
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Checked { result: fetch_latest(), manual });
            ctx.request_repaint();
        });
    }

    /// Starts downloading the release that was found.
    pub fn download(&mut self, ctx: &egui::Context) {
        let State::Available(release) = &self.state else { return };
        let release = release.clone();
        let total = release.asset_for(&self.kind).map_or(0, |a| a.size);
        self.state = State::Downloading { release: release.clone(), got: 0, total };
        if cfg!(test) {
            return;
        }
        let (tx, ctx, kind) = (self.tx.clone(), ctx.clone(), self.kind.clone());
        std::thread::spawn(move || {
            let progress = |got, total| {
                let _ = tx.send(Msg::Progress(got, total));
                ctx.request_repaint();
            };
            let _ = tx.send(Msg::Downloaded(fetch_update(&kind, &release, progress)));
            ctx.request_repaint();
        });
    }

    /// Takes in whatever the background work has reported.
    pub fn poll(&mut self, ctx: &egui::Context, settings: &mut Settings) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Checked { result, manual } => {
                    self.busy = false;
                    settings.last_check = now();
                    match result {
                        Ok(Some(r))
                            if is_newer(RELEASE, &r.version) && (manual || settings.skipped_update != r.version) =>
                        {
                            self.state = State::Available(r);
                            self.card_open = true;
                            if settings.install_updates && self.can_install() {
                                self.download(ctx);
                            }
                        }
                        Ok(_) if manual => {
                            self.state = State::UpToDate;
                            self.card_open = true;
                        }
                        Err(e) if manual => {
                            self.state = State::Failed(e);
                            self.card_open = true;
                        }
                        _ => self.state = State::Idle,
                    }
                }
                Msg::Progress(got, total) => {
                    if let State::Downloading { got: g, total: t, .. } = &mut self.state {
                        (*g, *t) = (got, total);
                    }
                }
                Msg::Downloaded(result) => {
                    let before = std::mem::replace(&mut self.state, State::Idle);
                    self.card_open = true;
                    self.state = match (result, before) {
                        (Ok(file), State::Downloading { release, .. }) => State::Ready { release, file },
                        (Err(e), _) => State::Failed(e),
                        (Ok(_), _) => State::Idle,
                    };
                }
            }
        }
    }

    /// Stops the notification from coming back for this version.
    pub fn skip(&mut self, settings: &mut Settings) {
        if let State::Available(r) = &self.state {
            settings.skipped_update = r.version.clone();
        }
        self.state = State::Idle;
        self.card_open = false;
    }

    /// Installs a downloaded update as the program closes, if one is waiting and wanted.
    pub fn finish(&mut self, settings: &Settings) {
        let relaunch = match self.install_on_exit {
            Some(relaunch) => relaunch,
            None if settings.install_updates => false,
            None => return,
        };
        if matches!(self.state, State::Ready { .. }) {
            let _ = self.apply(relaunch);
        }
    }

    /// Hands the downloaded file to the system, which replaces this program.
    fn apply(&mut self, relaunch: bool) -> Result<(), String> {
        let State::Ready { file, .. } = &self.state else { return Ok(()) };
        match &self.kind {
            Kind::Windows => std::process::Command::new(file)
                .args(installer_args(relaunch))
                .spawn()
                .map(drop)
                .map_err(|e| format!("The installer could not be started: {e}")),
            Kind::Mac { bundle } => std::process::Command::new("sh")
                .arg("-c")
                .arg(MAC_SCRIPT)
                .arg("markup-update")
                .arg(std::process::id().to_string())
                .arg(file)
                .arg(bundle)
                .arg(if relaunch { "1" } else { "0" })
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .map(drop)
                .map_err(|e| format!("The update could not be started: {e}")),
            Kind::AppImage { file: target } => {
                replace_appimage(file, target)?;
                if relaunch {
                    // The new copy must not inherit the paths of the one that is closing.
                    let _ = std::process::Command::new(target)
                        .env_remove("APPDIR")
                        .env_remove("APPIMAGE")
                        .env_remove("ARGV0")
                        .spawn();
                }
                Ok(())
            }
            Kind::Manual => Err("This copy cannot update itself.".to_owned()),
        }
    }
}

/// What the setup program is told. It runs without windows, and may start Markup again.
pub fn installer_args(relaunch: bool) -> Vec<&'static str> {
    let mut args = vec!["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/CLOSEAPPLICATIONS"];
    if relaunch {
        args.push("/RELAUNCH=1");
    }
    args
}

/// Waits for Markup to quit, swaps the app in the disk image for the installed one and
/// starts it again. Arguments: process id, disk image, installed app, 1 to start again.
const MAC_SCRIPT: &str = r#"pid="$1"; image="$2"; bundle="$3"; relaunch="$4"
n=0
while kill -0 "$pid" 2>/dev/null && [ "$n" -lt 100 ]; do sleep 0.3; n=$((n+1)); done
mount=$(mktemp -d /tmp/markup-update.XXXXXX) || exit 1
if hdiutil attach -nobrowse -readonly -noverify -mountpoint "$mount" "$image" >/dev/null 2>&1; then
  if [ -d "$mount/Markup.app" ]; then
    rm -rf "$bundle.update" && ditto "$mount/Markup.app" "$bundle.update" \
      && rm -rf "$bundle" && mv "$bundle.update" "$bundle" \
      && xattr -dr com.apple.quarantine "$bundle" 2>/dev/null
  fi
  hdiutil detach -quiet "$mount" 2>/dev/null || hdiutil detach -force -quiet "$mount" 2>/dev/null
fi
rmdir "$mount" 2>/dev/null
rm -f "$image"
if [ "$relaunch" = 1 ]; then open "$bundle"; fi
"#;

#[cfg(unix)]
fn replace_appimage(new: &Path, target: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(new, std::fs::Permissions::from_mode(0o755))
        .and_then(|()| std::fs::rename(new, target))
        .map_err(|e| format!("The AppImage could not be replaced: {e}"))
}

#[cfg(not(unix))]
fn replace_appimage(_: &Path, _: &Path) -> Result<(), String> {
    Err("AppImages are only used on Linux.".to_owned())
}

fn agent(timeout: Duration) -> ureq::Agent {
    let config = ureq::Agent::config_builder().timeout_global(Some(timeout)).user_agent("Markup-updater").build();
    ureq::Agent::new_with_config(config)
}

fn describe(e: &ureq::Error) -> String {
    format!("Markup could not reach the update server: {e}")
}

fn fetch_text(agent: &ureq::Agent, url: &str) -> Result<String, String> {
    let mut response = agent.get(url).call().map_err(|e| describe(&e))?;
    response.body_mut().read_to_string().map_err(|e| describe(&e))
}

fn fetch_latest() -> Result<Option<Release>, String> {
    let agent = agent(Duration::from_secs(30));
    match agent.get(API).header("Accept", "application/vnd.github+json").call() {
        Ok(mut response) => {
            let text = response.body_mut().read_to_string().map_err(|e| describe(&e))?;
            parse_release(&text).map(Some)
        }
        // A project with no releases has nothing to offer.
        Err(ureq::Error::StatusCode(404)) => Ok(None),
        Err(e) => Err(describe(&e)),
    }
}

/// Downloads the file for this kind of install and checks it against the published checksum.
fn fetch_update(kind: &Kind, release: &Release, progress: impl FnMut(u64, u64)) -> Result<PathBuf, String> {
    let asset = release.asset_for(kind).ok_or("This release has no download for this computer.")?;
    let sums = release.sums().ok_or("This release has no checksum list, so nothing was downloaded.")?;
    for file in [asset, sums] {
        if !file.url.starts_with(DOWNLOADS) {
            return Err("The download is not one of this project's release files, so it was refused.".to_owned());
        }
    }
    let name = Path::new(&asset.name).file_name().and_then(|n| n.to_str()).filter(|n| *n == asset.name);
    let name = name.ok_or("The download has an unsafe file name, so it was refused.")?;
    let agent = agent(Duration::from_secs(900));
    let expected = expected_hash(&fetch_text(&agent, &sums.url)?, name)
        .ok_or("The checksum list does not name this download, so it was refused.")?;
    let dest = match kind {
        Kind::AppImage { file } => {
            // Next to the program, so that it can be moved into place in one step.
            let own = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            file.with_file_name(format!(".{own}.update"))
        }
        _ => {
            let dir = std::env::temp_dir().join("Markup-update");
            std::fs::create_dir_all(&dir).map_err(|e| format!("A folder for the update could not be made: {e}"))?;
            dir.join(name)
        }
    };
    download_checked(&agent, &asset.url, &dest, &expected, asset.size, progress)?;
    Ok(dest)
}

/// Saves a file and keeps it only if its SHA-256 is the expected one.
fn download_checked(
    agent: &ureq::Agent,
    url: &str,
    dest: &Path,
    expected: &str,
    size: u64,
    mut progress: impl FnMut(u64, u64),
) -> Result<(), String> {
    let result = (|| {
        let mut response = agent.get(url).call().map_err(|e| describe(&e))?;
        let total = response.body().content_length().unwrap_or(size);
        let mut reader = response.body_mut().with_config().limit(400 * 1024 * 1024).reader();
        let mut file = std::fs::File::create(dest).map_err(|e| format!("The update could not be saved: {e}"))?;
        let mut hasher = Sha256::new();
        let mut buffer = vec![0u8; 64 * 1024];
        let (mut got, mut reported) = (0u64, 0u64);
        loop {
            let n = reader.read(&mut buffer).map_err(|e| format!("The download was interrupted: {e}"))?;
            if n == 0 {
                break;
            }
            hasher.update(&buffer[..n]);
            file.write_all(&buffer[..n]).map_err(|e| format!("The update could not be saved: {e}"))?;
            got += n as u64;
            if got - reported >= 128 * 1024 {
                reported = got;
                progress(got, total);
            }
        }
        file.sync_all().map_err(|e| format!("The update could not be saved: {e}"))?;
        progress(got, total.max(got));
        if hex(hasher.finalize()) != expected {
            return Err("The download did not match its checksum, so it was discarded.".to_owned());
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(dest);
    }
    result
}

/// A line of the patch notes, ready to show.
#[derive(Debug, PartialEq)]
pub enum Note {
    Heading(String),
    Bullet(String),
    Text(String),
}

/// Removes the Markdown marks that would show as stray characters in plain text.
fn plain(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(open) = rest.find('[') {
        let close = rest[open..].find("](").and_then(|m| rest[open + m..].find(')').map(|e| (open + m, open + m + e)));
        let Some((mid, end)) = close else { break };
        out.push_str(&rest[..open]);
        out.push_str(&rest[open + 1..mid]);
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out.replace("**", "").replace('`', "")
}

/// The part of a release description worth showing: what changed, without tables or download lists.
pub fn notes(text: &str) -> Vec<Note> {
    let mut out = Vec::new();
    let mut skipping = false;
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('|') || line.starts_with('<') {
            continue;
        }
        if line.starts_with('#') {
            let level = line.chars().take_while(|c| *c == '#').count();
            let title = line.trim_start_matches('#').trim();
            skipping = title.eq_ignore_ascii_case("downloads");
            // The title of the whole release is already shown above the notes.
            if level >= 3 && !skipping {
                out.push(Note::Heading(plain(title)));
            }
            continue;
        }
        if skipping {
            continue;
        }
        match line.strip_prefix("* ").or_else(|| line.strip_prefix("- ")) {
            Some(item) => out.push(Note::Bullet(plain(item))),
            None => out.push(Note::Text(plain(line))),
        }
    }
    out
}

/// "3 hours ago" for the settings window.
pub fn ago(last: u64, now: u64) -> String {
    if last == 0 {
        return "never".to_owned();
    }
    let secs = now.saturating_sub(last);
    let (n, unit) = match secs {
        0..=59 => return "just now".to_owned(),
        60..=3599 => (secs / 60, "minute"),
        3600..=86399 => (secs / 3600, "hour"),
        _ => (secs / 86400, "day"),
    };
    format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" })
}

pub fn unix_now() -> u64 {
    now()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn versions_are_ordered_by_numbers_then_letter() {
        assert!(is_newer("0.1.0", "0.1.0a"));
        assert!(is_newer("0.1.0a", "0.1.0b"));
        assert!(is_newer("0.1.0b", "0.1.1"));
        assert!(is_newer("0.1.9", "0.2.0"));
        assert!(is_newer("0.9.0", "v1.0.0"));
        assert!(!is_newer("0.1.0a", "0.1.0a"));
        assert!(!is_newer("0.1.0a", "0.1.0"));
        assert!(!is_newer("0.2.0", "0.1.9z"));
        for odd in ["", "x", "1.2", "1.2.3.4", "1.2.3-beta", "1.2.3A"] {
            assert!(!is_newer("0.1.0", odd), "{odd:?}");
            assert!(!is_newer(odd, "9.9.9"), "{odd:?}");
        }
    }

    const SAMPLE: &str = r###"{
        "tag_name": "v0.2.0",
        "name": "Markup 0.2.0",
        "body": "## Markup 0.2.0\n\n### Highlights\n\n* Faster **saving**\n* See [the guide](https://example.com)\n\n### Downloads\n\n| Platform | File |\n| --- | --- |\n| Windows | `a.exe` |\n\n`SHA256SUMS.txt` lists a checksum for each file.\n\n### Known limits\n\n* Pictures come from disk\n",
        "html_url": "https://github.com/MAGOOSKEE/markup/releases/tag/v0.2.0",
        "draft": false,
        "assets": [
            {"name": "Markup-0.2.0-windows-x86_64-setup.exe", "browser_download_url": "https://github.com/MAGOOSKEE/markup/releases/download/v0.2.0/Markup-0.2.0-windows-x86_64-setup.exe", "size": 5000000},
            {"name": "Markup-0.2.0-windows-x86_64.zip", "browser_download_url": "https://github.com/MAGOOSKEE/markup/releases/download/v0.2.0/Markup-0.2.0-windows-x86_64.zip", "size": 3000000},
            {"name": "Markup-0.2.0-macos-universal.dmg", "browser_download_url": "https://github.com/MAGOOSKEE/markup/releases/download/v0.2.0/Markup-0.2.0-macos-universal.dmg", "size": 8000000},
            {"name": "Markup-0.2.0-linux-x86_64.AppImage", "browser_download_url": "https://github.com/MAGOOSKEE/markup/releases/download/v0.2.0/Markup-0.2.0-linux-x86_64.AppImage", "size": 6000000},
            {"name": "SHA256SUMS.txt", "browser_download_url": "https://github.com/MAGOOSKEE/markup/releases/download/v0.2.0/SHA256SUMS.txt", "size": 300}
        ]
    }"###;

    #[test]
    fn a_release_is_read_and_the_right_file_is_chosen_for_each_install() {
        let r = parse_release(SAMPLE).expect("reads");
        assert_eq!(r.version, "0.2.0");
        assert_eq!(r.page_url(), "https://github.com/MAGOOSKEE/markup/releases/tag/v0.2.0");
        let pick = |k: Kind| r.asset_for(&k).map(|a| a.name.clone());
        assert_eq!(pick(Kind::Windows).as_deref(), Some("Markup-0.2.0-windows-x86_64-setup.exe"));
        assert_eq!(
            pick(Kind::Mac { bundle: "/Applications/Markup.app".into() }).as_deref(),
            Some("Markup-0.2.0-macos-universal.dmg")
        );
        assert_eq!(
            pick(Kind::AppImage { file: "/x/Markup.AppImage".into() }).as_deref(),
            Some("Markup-0.2.0-linux-x86_64.AppImage")
        );
        assert_eq!(pick(Kind::Manual), None);
        assert_eq!(r.sums().map(|a| a.name.as_str()), Some("SHA256SUMS.txt"));
        assert!(parse_release("not json").is_err());
    }

    #[test]
    fn a_page_outside_the_project_is_not_opened() {
        let mut r = parse_release(SAMPLE).expect("reads");
        r.page = "https://evil.example/".to_owned();
        assert_eq!(r.page_url(), PAGE);
    }

    #[test]
    fn patch_notes_keep_what_changed_and_drop_tables_and_download_lists() {
        let r = parse_release(SAMPLE).expect("reads");
        assert_eq!(
            notes(&r.notes),
            [
                Note::Heading("Highlights".into()),
                Note::Bullet("Faster saving".into()),
                Note::Bullet("See the guide".into()),
                Note::Heading("Known limits".into()),
                Note::Bullet("Pictures come from disk".into()),
            ]
        );
    }

    #[test]
    fn checksums_are_found_by_file_name() {
        let hash = "a".repeat(64);
        let other = "b".repeat(64);
        let sums = format!("{hash}  Markup-1.zip\n{other} *Markup-2.exe\nnot a line\n{}  short.txt\n", "c".repeat(10));
        assert_eq!(expected_hash(&sums, "Markup-1.zip").as_deref(), Some(hash.as_str()));
        assert_eq!(expected_hash(&sums, "Markup-2.exe").as_deref(), Some(other.as_str()));
        assert_eq!(expected_hash(&sums, "short.txt"), None);
        assert_eq!(expected_hash(&sums, "missing"), None);
    }

    #[test]
    fn only_this_projects_release_files_are_downloaded() {
        let mut r = parse_release(SAMPLE).expect("reads");
        let kind = Kind::Windows;
        r.assets[0].url = "https://evil.example/Markup-0.2.0-windows-x86_64-setup.exe".to_owned();
        let err = fetch_update(&kind, &r, |_, _| {}).expect_err("refused");
        assert!(err.contains("refused"), "{err}");
        let mut r = parse_release(SAMPLE).expect("reads");
        r.assets.retain(|a| a.name != SUMS);
        let err = fetch_update(&kind, &r, |_, _| {}).expect_err("no checksums");
        assert!(err.contains("checksum"), "{err}");
    }

    fn serve(body: Vec<u8>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("binds");
        let port = listener.local_addr().expect("address").port();
        std::thread::spawn(move || {
            for stream in listener.incoming().take(4) {
                let mut s = stream.expect("connection");
                let mut request = [0u8; 2048];
                let _ = s.read(&mut request);
                let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = s.write_all(head.as_bytes());
                let _ = s.write_all(&body);
            }
        });
        format!("http://127.0.0.1:{port}/file")
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("markup-update-test-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("folder");
        dir
    }

    #[test]
    fn a_download_is_kept_only_when_its_checksum_matches() {
        let body: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
        let url = serve(body.clone());
        let dir = temp("download");
        let dest = dir.join("file.bin");
        let right = hex(Sha256::digest(&body));
        let mut last = (0, 0);
        download_checked(&agent(Duration::from_secs(20)), &url, &dest, &right, body.len() as u64, |g, t| last = (g, t))
            .expect("matching download");
        assert_eq!(std::fs::read(&dest).expect("saved"), body);
        assert_eq!(last, (body.len() as u64, body.len() as u64));

        let wrong = "0".repeat(64);
        let err =
            download_checked(&agent(Duration::from_secs(20)), &url, &dest, &wrong, 0, |_, _| {}).expect_err("mismatch");
        assert!(err.contains("checksum"), "{err}");
        assert!(!dest.exists(), "a file that fails the check is deleted");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_failed_connection_reports_and_leaves_nothing() {
        let dir = temp("failed");
        let dest = dir.join("file.bin");
        let err = download_checked(
            &agent(Duration::from_secs(5)),
            "http://127.0.0.1:9/none",
            &dest,
            &"0".repeat(64),
            0,
            |_, _| {},
        )
        .expect_err("nothing is listening");
        assert!(err.contains("update server"), "{err}");
        assert!(!dest.exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_installer_is_started_without_windows_and_may_relaunch() {
        assert!(installer_args(false).contains(&"/VERYSILENT"));
        assert!(!installer_args(false).iter().any(|a| a.starts_with("/RELAUNCH")));
        assert!(installer_args(true).contains(&"/RELAUNCH=1"));
    }

    #[test]
    fn automatic_checks_wait_for_their_turn() {
        let mut updater = Updater::new();
        let mut settings = Settings::default();
        assert!(updater.due(&settings));
        settings.check_updates = false;
        assert!(!updater.due(&settings), "switched off");
        settings.check_updates = true;
        settings.last_check = unix_now();
        assert!(!updater.due(&settings), "asked a moment ago");
        settings.last_check = 1;
        assert!(updater.due(&settings));
        updater.check(&egui::Context::default(), false);
        assert!(!updater.due(&settings), "an attempt was just made");
    }

    #[test]
    fn times_are_told_in_words() {
        assert_eq!(ago(0, 1000), "never");
        assert_eq!(ago(1000, 1030), "just now");
        assert_eq!(ago(1000, 1000 + 60), "1 minute ago");
        assert_eq!(ago(1000, 1000 + 3 * 3600), "3 hours ago");
        assert_eq!(ago(1000, 1000 + 2 * 86400), "2 days ago");
    }

    #[cfg(unix)]
    #[test]
    fn an_appimage_is_replaced_in_one_step_and_made_runnable() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp("appimage");
        let target = dir.join("Markup.AppImage");
        let new = dir.join(".Markup.AppImage.update");
        std::fs::write(&target, b"old").expect("old");
        std::fs::write(&new, b"new").expect("new");
        replace_appimage(&new, &target).expect("replaced");
        assert_eq!(std::fs::read(&target).expect("read"), b"new");
        assert!(!new.exists());
        assert_eq!(std::fs::metadata(&target).expect("meta").permissions().mode() & 0o111, 0o111);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn the_mac_script_is_valid_shell() {
        let status = std::process::Command::new("sh").arg("-n").arg("-c").arg(MAC_SCRIPT).status().expect("sh runs");
        assert!(status.success());
    }
}
