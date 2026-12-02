//! The open document and its file. Shared between the window and the AI channel.

use markup_core::Editor;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

type Stamp = Option<(SystemTime, u64)>;

#[derive(Default)]
pub struct Session {
    pub editor: Editor,
    pub path: Option<PathBuf>,
    stamp: Stamp,
    dirty: Option<(u64, bool)>,
}

fn stamp(path: &Path) -> Stamp {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

impl Session {
    /// The page shown on first launch, and again from the Help menu. It has no file.
    pub fn welcome() -> Self {
        Self { editor: Editor::from_markdown(include_str!("../../../assets/welcome.md")), ..Self::default() }
    }

    pub fn open(path: &Path) -> Result<Self, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("Could not open {}: {e}", path.display()))?;
        let text = String::from_utf8(bytes).map_err(|_| "This file is not UTF-8 text.".to_owned())?;
        let path = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
        Ok(Self { editor: Editor::from_markdown(&text), stamp: stamp(&path), path: Some(path), dirty: None })
    }

    pub fn name(&self) -> String {
        let name = self.path.as_ref().and_then(|p| p.file_name());
        name.map_or("Untitled".to_owned(), |n| n.to_string_lossy().into_owned())
    }

    pub fn is_dirty(&mut self) -> bool {
        match self.dirty {
            Some((r, d)) if r == self.editor.revision => d,
            _ => {
                let d = self.editor.is_dirty();
                self.dirty = Some((self.editor.revision, d));
                d
            }
        }
    }

    pub fn changed_on_disk(&self) -> bool {
        self.path.as_ref().is_some_and(|p| {
            let now = stamp(p);
            now.is_some() && now != self.stamp
        })
    }

    pub fn save(&mut self) -> Result<(), String> {
        let path = self.path.clone().ok_or("The document has no file yet.")?;
        write_file(&path, self.editor.markdown().as_bytes())
            .map_err(|e| format!("Could not save {}: {e}", path.display()))?;
        self.stamp = stamp(&path);
        self.editor.mark_saved();
        self.dirty = None;
        Ok(())
    }

    pub fn save_as(&mut self, path: PathBuf) -> Result<(), String> {
        let before = self.path.replace(path);
        let result = self.save();
        if result.is_err() {
            self.path = before;
        }
        result
    }
}

/// Writes beside the target and renames, so a failure never leaves half a file.
pub fn write_file(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let target = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let name = target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let temp = target.with_file_name(format!(".{name}.{}.tmp", std::process::id()));
    let result = (|| {
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&temp)?;
        f.write_all(data)?;
        f.sync_all()?;
        if let Ok(meta) = std::fs::metadata(&target) {
            let _ = std::fs::set_permissions(&temp, meta.permissions());
        }
        std::fs::rename(&temp, &target)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    result
}
