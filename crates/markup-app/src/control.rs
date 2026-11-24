//! A loopback channel that lets the MCP server reach the open document.
//! It exists only while AI access is on, and every request needs the session token.

use crate::session::Session;
use eframe::egui;
use markup_core::api::{self, Request};
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const MAX_REQUEST: u64 = 16 * 1024 * 1024;

#[derive(Deserialize)]
struct Envelope {
    token: String,
    request: Request,
}

pub struct Control {
    stop: Arc<AtomicBool>,
    port: u16,
    file: PathBuf,
    token: String,
    pub calls: Arc<AtomicU64>,
}

impl Control {
    pub fn start(session: Arc<Mutex<Session>>, ctx: egui::Context) -> Result<Self, String> {
        let fail = |e: std::io::Error| format!("Could not start AI access: {e}");
        let dir = crate::settings::folder().ok_or("No settings folder is available.")?;
        std::fs::create_dir_all(&dir).map_err(fail)?;
        let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(fail)?;
        let port = listener.local_addr().map_err(fail)?.port();
        let mut raw = [0u8; 32];
        getrandom::fill(&mut raw).map_err(|e| format!("Could not start AI access: {e}"))?;
        let token: String = raw.iter().map(|b| format!("{b:02x}")).collect();

        let file = dir.join("control.json");
        let _ = std::fs::remove_file(&file);
        let mut open = std::fs::OpenOptions::new();
        open.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
        let text = json!({ "port": port, "token": token }).to_string();
        open.open(&file).and_then(|mut f| f.write_all(text.as_bytes())).map_err(fail)?;

        let stop = Arc::new(AtomicBool::new(false));
        let calls = Arc::new(AtomicU64::new(0));
        let (stopped, secret, count) = (stop.clone(), token.clone(), calls.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                if stopped.load(Ordering::Relaxed) {
                    break;
                }
                let Ok(stream) = stream else { continue };
                let (session, ctx, secret, count) = (session.clone(), ctx.clone(), secret.clone(), count.clone());
                std::thread::spawn(move || {
                    let _ = serve(stream, &secret, &session, &ctx, &count);
                });
            }
        });
        Ok(Self { stop, port, file, token, calls })
    }
}

impl Drop for Control {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = TcpStream::connect(("127.0.0.1", self.port));
        // Another window may have taken over the file since.
        let ours = std::fs::read_to_string(&self.file).is_ok_and(|t| t.contains(&self.token));
        if ours {
            let _ = std::fs::remove_file(&self.file);
        }
    }
}

fn serve(
    stream: TcpStream,
    secret: &str,
    session: &Mutex<Session>,
    ctx: &egui::Context,
    calls: &AtomicU64,
) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    let mut line = String::new();
    BufReader::new((&stream).take(MAX_REQUEST)).read_line(&mut line)?;
    let reply = match serde_json::from_str::<Envelope>(&line) {
        Ok(e) if same(&e.token, secret) => {
            calls.fetch_add(1, Ordering::Relaxed);
            let result = answer(session, e.request);
            ctx.request_repaint();
            match result {
                Ok(v) => json!({ "ok": v }),
                Err(m) => json!({ "error": m }),
            }
        }
        Ok(_) => json!({ "error": "Not authorized." }),
        Err(e) => json!({ "error": format!("Bad request: {e}") }),
    };
    let mut out = &stream;
    out.write_all(reply.to_string().as_bytes())?;
    out.write_all(b"\n")
}

fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |acc, (x, y)| acc | (x ^ y)) == 0
}

pub fn answer(session: &Mutex<Session>, request: Request) -> Result<Value, String> {
    let mut s = session.lock().map_err(|_| "The editor is not available.")?;
    if let Request::Save { revision } = request {
        api::check(&s.editor, revision)?;
        if s.path.is_none() {
            return Err("The document has never been saved. Ask the user to save it first.".into());
        }
        if s.changed_on_disk() {
            return Err("The file changed on disk. Ask the user to resolve this in Markup.".into());
        }
        s.save()?;
        return Ok(json!({ "saved": true, "revision": s.editor.revision }));
    }
    let mut value = api::handle(&mut s.editor, request)?;
    let (name, unsaved) = (s.name(), s.is_dirty());
    if let Some(o) = value.as_object_mut() {
        o.insert("file".into(), name.into());
        o.insert("unsaved_changes".into(), unsaved.into());
    }
    Ok(value)
}
