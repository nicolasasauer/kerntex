//! Forwards MCP messages between the agent (stdio) and the KernTeX app.
//!
//! Messages are newline-delimited JSON-RPC, as MCP's stdio transport
//! requires. While KernTeX isn't connected, requests about the server itself
//! (`initialize`, `ping`, `tools/list`, `server/discover`) are answered by
//! [`OfflineServer`]. Any other request connects to KernTeX, which may start
//! it. A session that began with `initialize` (protocol 2025-11-25 and older)
//! is then opened again in the app by replaying the agent's `initialize`;
//! the app's answer to that is dropped, since the agent already has one.
//! From then on bytes are copied both ways unchanged.

use crate::offline::OfflineServer;
use serde_json::Value;
use std::io;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};

/// Request id of the replayed `initialize`, so its answer can be recognized.
const REPLAY_ID: &str = "kerntex-mcp-replayed-initialize";

/// Requests answered without KernTeX.
const ANSWERED_OFFLINE: [&str; 4] = ["initialize", "ping", "tools/list", "server/discover"];

/// Serves the agent on `input`/`output` until either side closes. `connect`
/// reaches KernTeX (starting it if it should); it's called on the first
/// request that needs the app, and again on the next one if it failed.
pub async fn run<I, O, S>(input: I, mut output: O, mut connect: impl AsyncFnMut() -> Result<S, String>) -> io::Result<()>
where
    I: AsyncRead + Unpin,
    O: AsyncWrite + Unpin,
    S: AsyncRead + AsyncWrite + Unpin,
{
    let mut input = BufReader::new(input);
    let offline = OfflineServer::new();
    let unavailable = offline.unavailable();
    let (ours, theirs) = tokio::io::duplex(1 << 20);
    tokio::spawn(async move {
        if let Ok(running) = rmcp::serve_server(offline, theirs).await {
            let _ = running.waiting().await;
        }
    });
    let (offline_out, mut offline_in) = tokio::io::split(ours);
    let mut offline_out = BufReader::new(offline_out);

    // The agent's `initialize` and `notifications/initialized`, to replay.
    let mut handshake: Vec<String> = Vec::new();
    let mut line = String::new();
    loop {
        line.clear();
        if input.read_line(&mut line).await? == 0 {
            return Ok(());
        }
        let message = line.trim_end();
        if message.is_empty() {
            continue;
        }
        let parsed: Value = serde_json::from_str(message).unwrap_or(Value::Null);
        let method = parsed.get("method").and_then(Value::as_str);
        let id = parsed.get("id").filter(|id| !id.is_null()).cloned();

        let offline_ok = match method {
            Some("initialize") => {
                handshake = vec![message.to_string()];
                true
            }
            Some("notifications/initialized") if !handshake.is_empty() => {
                handshake.push(message.to_string());
                true
            }
            Some(m) if ANSWERED_OFFLINE.contains(&m) => true,
            // Nothing else the agent tells a server matters before KernTeX
            // is connected (e.g. cancelling a request answered already).
            Some(m) if m.starts_with("notifications/") => continue,
            _ => false,
        };
        if offline_ok && exchange(&mut offline_in, &mut offline_out, message, id.as_ref(), &mut output).await.is_ok() {
            continue;
        }

        match connect().await {
            Ok(app) => {
                let replay: Vec<&str> = handshake.iter().map(String::as_str).filter(|l| *l != message).collect();
                return online(input, output, app, &replay, message).await;
            }
            Err(reason) => {
                if method == Some("tools/call") {
                    *unavailable.lock().unwrap() = reason;
                    exchange(&mut offline_in, &mut offline_out, message, id.as_ref(), &mut output).await?;
                } else if let Some(id) = id {
                    let error = serde_json::json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32603, "message": reason } });
                    write_line(&mut output, &error.to_string()).await?;
                }
            }
        }
    }
}

/// Sends `message` to the offline server and, for a request, passes its answer on.
async fn exchange(
    to: &mut (impl AsyncWrite + Unpin),
    from: &mut (impl AsyncBufReadExt + Unpin),
    message: &str,
    id: Option<&Value>,
    output: &mut (impl AsyncWrite + Unpin),
) -> io::Result<()> {
    write_line(to, message).await?;
    let Some(id) = id else { return Ok(()) };
    loop {
        let answer = read_message(from).await?;
        write_line(output, &answer).await?;
        if response_id(&answer).as_ref() == Some(id) {
            return Ok(());
        }
    }
}

/// Opens the session in the app, sends `first`, then copies both ways.
async fn online<I, O, S>(input: BufReader<I>, mut output: O, app: S, replay: &[&str], first: &str) -> io::Result<()>
where
    I: AsyncRead + Unpin,
    O: AsyncWrite + Unpin,
    S: AsyncRead + AsyncWrite + Unpin,
{
    let (app_out, mut app_in) = tokio::io::split(app);
    let mut app_out = BufReader::new(app_out);
    for message in replay {
        let mut parsed: Value = serde_json::from_str(message).unwrap_or(Value::Null);
        if parsed.get("method").and_then(Value::as_str) != Some("initialize") {
            write_line(&mut app_in, message).await?;
            continue;
        }
        parsed["id"] = Value::String(REPLAY_ID.into());
        write_line(&mut app_in, &parsed.to_string()).await?;
        loop {
            let answer = read_message(&mut app_out).await?;
            if response_id(&answer).and_then(|id| id.as_str().map(|s| s == REPLAY_ID)) == Some(true) {
                break;
            }
            write_line(&mut output, &answer).await?;
        }
    }
    write_line(&mut app_in, first).await?;
    let mut input = input;
    tokio::select! {
        r = copy_flushing(&mut app_out, &mut output) => r,
        r = copy_flushing(&mut input, &mut app_in) => r,
    }
}

/// Connects the agent to an app that is already running.
pub async fn forward<I, O, S>(input: I, output: O, app: S) -> io::Result<()>
where
    I: AsyncRead + Unpin,
    O: AsyncWrite + Unpin,
    S: AsyncRead + AsyncWrite + Unpin,
{
    let (mut app_out, mut app_in) = tokio::io::split(app);
    let (mut input, mut output) = (input, output);
    tokio::select! {
        r = copy_flushing(&mut app_out, &mut output) => r,
        r = copy_flushing(&mut input, &mut app_in) => r,
    }
}

fn response_id(message: &str) -> Option<Value> {
    let parsed: Value = serde_json::from_str(message).ok()?;
    if parsed.get("method").is_some() {
        return None;
    }
    parsed.get("id").cloned()
}

async fn read_message(from: &mut (impl AsyncBufReadExt + Unpin)) -> io::Result<String> {
    let mut line = String::new();
    loop {
        line.clear();
        if from.read_line(&mut line).await? == 0 {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "connection closed"));
        }
        if !line.trim().is_empty() {
            return Ok(line.trim_end().to_string());
        }
    }
}

async fn write_line(to: &mut (impl AsyncWrite + Unpin), message: &str) -> io::Result<()> {
    to.write_all(message.as_bytes()).await?;
    to.write_all(b"\n").await?;
    to.flush().await
}

/// Like `tokio::io::copy`, but flushes after every read so messages aren't held back.
async fn copy_flushing(from: &mut (impl AsyncRead + Unpin), to: &mut (impl AsyncWrite + Unpin)) -> io::Result<()> {
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = from.read(&mut buf).await?;
        if n == 0 {
            return Ok(());
        }
        to.write_all(&buf[..n]).await?;
        to.flush().await?;
    }
}

#[cfg(test)]
mod tests;
