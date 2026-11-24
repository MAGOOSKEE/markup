//! An MCP server over stdio that works on the document open in Markup.

use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{CallToolResult, ContentBlock, Implementation, ServerCapabilities, ServerConfig};
use rmcp::{ServerHandler, ServiceExt, schemars, tool, tool_handler, tool_router};
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::time::Duration;

const CLOSED: &str = "Markup is not reachable. Ask the user to open Markup and turn on AI access in its AI menu.";

#[derive(Deserialize)]
struct Channel {
    port: u16,
    token: String,
}

fn send(request: Value) -> Result<Value, String> {
    let file = dirs::config_dir().ok_or(CLOSED)?.join("Markup").join("control.json");
    let text = std::fs::read_to_string(file).map_err(|_| CLOSED)?;
    let channel: Channel = serde_json::from_str(&text).map_err(|_| CLOSED)?;
    let mut stream = TcpStream::connect(("127.0.0.1", channel.port)).map_err(|_| CLOSED)?;
    let wait = Some(Duration::from_secs(30));
    stream.set_read_timeout(wait).and_then(|_| stream.set_write_timeout(wait)).map_err(|e| e.to_string())?;
    let line = json!({ "token": channel.token, "request": request }).to_string() + "\n";
    stream.write_all(line.as_bytes()).map_err(|e| e.to_string())?;
    let mut reply = String::new();
    BufReader::new(stream).read_line(&mut reply).map_err(|e| e.to_string())?;
    let mut value: Value = serde_json::from_str(&reply).map_err(|_| "Markup sent an unreadable reply.")?;
    if let Some(error) = value.get("error").and_then(Value::as_str) {
        return Err(error.to_owned());
    }
    Ok(value["ok"].take())
}

async fn call(method: &'static str, params: Option<Value>) -> CallToolResult {
    let mut request = json!({ "method": method });
    if let Some(p) = params {
        request["params"] = p;
    }
    let result = tokio::task::spawn_blocking(move || send(request)).await;
    match result.unwrap_or_else(|e| Err(e.to_string())) {
        Ok(v) => CallToolResult::success(vec![ContentBlock::text(v.to_string())]),
        Err(m) => CallToolResult::error(vec![ContentBlock::text(m)]),
    }
}

#[derive(Deserialize, schemars::JsonSchema)]
struct FindArgs {
    /// Text to look for.
    text: String,
    #[serde(default)]
    match_case: bool,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct InsertArgs {
    /// Revision from the latest read.
    revision: u64,
    /// Block index to insert before. Use block_count to append.
    index: usize,
    /// Markdown to insert.
    markdown: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct ReplaceArgs {
    /// Revision from the latest read.
    revision: u64,
    /// First block to replace.
    start: usize,
    /// Block after the last one to replace.
    end: usize,
    /// Markdown that takes their place.
    markdown: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct DeleteArgs {
    /// Revision from the latest read.
    revision: u64,
    /// First block to delete.
    start: usize,
    /// Block after the last one to delete.
    end: usize,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct TextArgs {
    /// Revision from the latest read.
    revision: u64,
    /// Text to find.
    find: String,
    /// Text that replaces every match. Formatting is kept.
    replace: String,
    #[serde(default)]
    match_case: bool,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct RevisionArgs {
    /// Revision from the latest read.
    revision: u64,
}

#[derive(Clone)]
struct Markup;

#[tool_router]
impl Markup {
    #[tool(description = "Read the open document: its Markdown, its numbered blocks and the revision that edits need.")]
    async fn get_document(&self) -> CallToolResult {
        call("get_document", None).await
    }

    #[tool(description = "List the headings of the open document with their block indexes.")]
    async fn get_outline(&self) -> CallToolResult {
        call("get_outline", None).await
    }

    #[tool(description = "Read what the user has selected in the open document.")]
    async fn get_selection(&self) -> CallToolResult {
        call("get_selection", None).await
    }

    #[tool(description = "Find text in the open document.")]
    async fn find_text(&self, Parameters(a): Parameters<FindArgs>) -> CallToolResult {
        call("find", Some(json!({ "text": a.text, "match_case": a.match_case }))).await
    }

    #[tool(description = "Insert Markdown before a block.")]
    async fn insert_blocks(&self, Parameters(a): Parameters<InsertArgs>) -> CallToolResult {
        call("insert_blocks", Some(json!({ "revision": a.revision, "index": a.index, "markdown": a.markdown }))).await
    }

    #[tool(description = "Replace a range of blocks with Markdown.")]
    async fn replace_blocks(&self, Parameters(a): Parameters<ReplaceArgs>) -> CallToolResult {
        let p = json!({ "revision": a.revision, "start": a.start, "end": a.end, "markdown": a.markdown });
        call("replace_blocks", Some(p)).await
    }

    #[tool(description = "Delete a range of blocks.")]
    async fn delete_blocks(&self, Parameters(a): Parameters<DeleteArgs>) -> CallToolResult {
        call("delete_blocks", Some(json!({ "revision": a.revision, "start": a.start, "end": a.end }))).await
    }

    #[tool(description = "Replace every match of some text.")]
    async fn replace_text(&self, Parameters(a): Parameters<TextArgs>) -> CallToolResult {
        let p = json!({ "revision": a.revision, "find": a.find, "replace": a.replace, "match_case": a.match_case });
        call("replace_text", Some(p)).await
    }

    #[tool(description = "Undo the latest change to the open document.")]
    async fn undo(&self, Parameters(a): Parameters<RevisionArgs>) -> CallToolResult {
        call("undo", Some(json!({ "revision": a.revision }))).await
    }

    #[tool(description = "Save the open document to its existing file.")]
    async fn save_document(&self, Parameters(a): Parameters<RevisionArgs>) -> CallToolResult {
        call("save", Some(json!({ "revision": a.revision }))).await
    }
}

#[tool_handler]
impl ServerHandler for Markup {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("markup", env!("CARGO_PKG_VERSION")))
            .with_instructions(
                "Reads and edits the document open in the Markup editor. Read first, then pass the revision you \
                 received to each edit. Every edit returns the next revision and is one undo step for the user.",
            )
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    Markup.serve(rmcp::transport::stdio()).await?.waiting().await?;
    Ok(())
}
