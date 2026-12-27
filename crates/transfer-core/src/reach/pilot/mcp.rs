//! The Model Context Protocol, as far as it is needed to offer tools: one JSON
//! message a line. It names what there is and passes requests on. It holds no
//! prompt, and nothing an agent says here is more than a request.
use super::*;
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader},
    sync::mpsc,
};

/// The versions this speaks, the newest first. They differ in nothing used here.
const VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
/// The longest line read.
const LONGEST: usize = 256 * 1024;
const AT_ONCE: usize = 8;

pub fn base64(bytes: &[u8]) -> String {
    use ::base64::{Engine as _, engine::general_purpose::STANDARD};
    STANDARD.encode(bytes)
}

fn tools() -> Value {
    let number = json!({"type": "integer", "minimum": 0});
    let word = json!({"type": "string"});
    let tool = |name: &str, about: &str, looks: bool, needs: Value, may: Value| {
        let mut all = needs.as_object().cloned().unwrap_or_default();
        let needs: Vec<String> = all.keys().cloned().collect();
        all.extend(may.as_object().cloned().unwrap_or_default());
        json!({
            "name": name,
            "description": about,
            "inputSchema": {
                "type": "object",
                "properties": all,
                "required": needs,
                "additionalProperties": false,
            },
            "annotations": {"readOnlyHint": looks, "openWorldHint": true},
        })
    };
    json!([
        tool(
            "windows",
            "Lists the open windows that are not private.",
            true,
            json!({}),
            json!({})
        ),
        tool(
            "read_window",
            "Reads the buttons, fields and texts of one window, each with a number. Prefer this to picture.",
            true,
            json!({"window": number}),
            json!({})
        ),
        tool(
            "picture",
            "Takes one picture of a window, or only of one element of the last read_window.",
            true,
            json!({"window": number}),
            json!({"element": number})
        ),
        tool(
            "press",
            "Asks the person to approve one click on an element of the last read_window.",
            false,
            json!({"window": number, "element": number}),
            json!({})
        ),
        tool(
            "write",
            "Asks the person to approve a click on a text field and typing this text, one line of at most 500 letters.",
            false,
            json!({"window": number, "element": number, "text": word}),
            json!({})
        ),
        tool(
            "run",
            "Asks the person to approve running one program with these arguments. There is no shell.",
            false,
            json!({"program": word}),
            json!({"args": {"type": "array", "items": word}, "folder": word})
        ),
        tool(
            "check",
            "Waits up to 50 seconds for what came of a request that returned an id. For a program, gives its output from byte `from` on.",
            true,
            json!({"id": word}),
            json!({"from": number})
        ),
        tool(
            "say",
            "Shows the person one line about what you are doing.",
            true,
            json!({"text": word}),
            json!({})
        ),
        tool(
            "listen",
            "Waits up to 50 seconds for the person to send something, or to let you go on after they took over.",
            true,
            json!({}),
            json!({})
        ),
    ])
}

fn failed(id: Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}
/// The answer to one line, or nothing where none is wanted.
pub async fn answer(pilot: &Arc<Pilot>, line: &[u8]) -> Option<Value> {
    let Ok(Value::Object(mut ask)) = serde_json::from_slice(line) else {
        return Some(failed(Value::Null, -32700, "Not one JSON object"));
    };
    let id = ask.remove("id");
    let (Some(Value::String(method)), true) = (
        ask.remove("method"),
        id.as_ref().is_none_or(|i| i.is_string() || i.is_number()),
    ) else {
        // An answer to something never asked, or nothing at all.
        return id.map(|_| failed(Value::Null, -32600, "Not a request"));
    };
    // Without a number it is only told, and nothing here follows from that.
    let id = id?;
    let params = ask.remove("params").filter(Value::is_object);
    let mut params = params.unwrap_or_else(|| json!({}));
    let result = match method.as_str() {
        "initialize" => {
            let name = params["clientInfo"]["name"].as_str().unwrap_or("");
            pilot.arrive(if name.is_empty() { "An agent" } else { name });
            let asked = params["protocolVersion"].as_str().unwrap_or("");
            let version = VERSIONS.iter().find(|v| **v == asked);
            json!({
                "protocolVersion": version.unwrap_or(&VERSIONS[0]),
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "bloop", "version": env!("CARGO_PKG_VERSION")},
            })
        }
        "ping" => json!({}),
        "tools/list" => json!({"tools": tools()}),
        "tools/call" => {
            let args = params["arguments"].take();
            let tool = params["name"].as_str().unwrap_or("");
            match pilot.call(tool, args).await {
                Ok(content) => json!({"content": content, "isError": false}),
                Err(why) => json!({"content": [text(&json!({"refused": why}))], "isError": true}),
            }
        }
        _ => return Some(failed(id, -32601, "No such method")),
    };
    Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

/// The agent sits here until this is dropped.
struct Here<'a>(&'a Pilot);
impl Drop for Here<'_> {
    fn drop(&mut self) {
        self.0.here(false);
    }
}
/// Answers one agent until it leaves. A second one is turned away.
pub async fn serve(
    pilot: Arc<Pilot>,
    from: impl AsyncRead + Unpin,
    mut to: impl AsyncWrite + Unpin,
) -> Result<()> {
    let _seat = pilot.seat.try_acquire().context("Another agent is here")?;
    pilot.arrive("An agent");
    pilot.here(true);
    let _here = Here(&pilot);
    let mut from = BufReader::new(from);
    let (say, mut says) = mpsc::channel::<Value>(AT_ONCE * 2);
    let mut asks = JoinSet::new();
    let mut line = vec![];
    loop {
        let room = (LONGEST - line.len()) as u64;
        let mut next = (&mut from).take(room);
        tokio::select! {
            Some(value) = says.recv() => {
                let mut bytes = serde_json::to_vec(&value)?;
                bytes.push(b'\n');
                to.write_all(&bytes).await?;
                to.flush().await?;
            }
            Some(_) = asks.join_next() => {}
            // What was read when another branch comes first stays in `line`.
            read = next.read_until(b'\n', &mut line) => {
                read?;
                if line.pop() != Some(b'\n') {
                    // The end, or a line without one.
                    return Ok(());
                }
                let line = std::mem::take(&mut line);
                if line.trim_ascii().is_empty() {
                    continue;
                }
                if asks.len() >= AT_ONCE {
                    let _ = say.try_send(failed(Value::Null, -32000, "Too much at once"));
                    continue;
                }
                let (pilot, say) = (pilot.clone(), say.clone());
                asks.spawn(async move {
                    if let Some(value) = answer(&pilot, &line).await {
                        let _ = say.send(value).await;
                    }
                });
            }
        }
    }
}
