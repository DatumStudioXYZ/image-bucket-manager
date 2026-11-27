use std::collections::HashMap;
use std::convert::Infallible;
use std::error::Error;
use std::sync::{Arc, Mutex};

use axum::{
    Router,
    extract::Query,
    response::sse::{Event, Sse},
    routing::{get, post},
};
use futures_util::stream::Stream;
use serde::Deserialize;
use tokio::io::AsyncBufReadExt;
use tokio::sync::mpsc;

use crate::protocol::{self, JsonRpcRequest, JsonRpcResponse, ServerState};

type Sessions = Arc<Mutex<HashMap<String, mpsc::UnboundedSender<String>>>>;

// ── Stdio transport ───────────────────────────────────────────────

pub async fn run_stdio_transport(state: ServerState) -> Result<(), Box<dyn Error + Send + Sync>> {
    let stdin = tokio::io::BufReader::new(tokio::io::stdin());
    let mut lines = stdin.lines();

    while let Ok(Some(line)) = lines.next_line().await {
        if line.trim().is_empty() {
            continue;
        }
        let req: JsonRpcRequest = match serde_json::from_str(&line) {
            Ok(r) => r,
            Err(e) => {
                let err = JsonRpcResponse::invalid_request(None, &format!("Parse error: {e}"));
                println!("{}", serialize_response(&err));
                continue;
            }
        };
        let resp = protocol::handle_request(&state, &req).await;
        println!("{}", serialize_response(&resp));
    }
    Ok(())
}

// ── HTTP+SSE transport ────────────────────────────────────────────

#[derive(Deserialize)]
struct MessageQuery {
    session_id: Option<String>,
}

pub async fn run_http_transport(
    state: ServerState,
    port: u16,
) -> Result<(), Box<dyn Error + Send + Sync>> {
    let sessions: Sessions = Arc::new(Mutex::new(HashMap::new()));

    let app = Router::new()
        .route("/sse", get(sse_handler))
        .route("/message", post(message_handler))
        .with_state((state, sessions));

    let addr = format!("127.0.0.1:{port}");
    eprintln!("MCP HTTP server listening on {addr}");
    let listener = tokio::net::TcpListener::bind(&addr).await.map_err(|e| {
        Box::<dyn Error + Send + Sync>::from(std::io::Error::other(format!(
            "Failed to bind {addr}: {e}"
        )))
    })?;
    axum::serve(listener, app).await.map_err(|e| {
        Box::<dyn Error + Send + Sync>::from(std::io::Error::other(format!(
            "HTTP server error: {e}"
        )))
    })?;
    Ok(())
}

async fn sse_handler(
    state: axum::extract::State<(ServerState, Sessions)>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let (_, sessions) = &*state;
    let (tx, mut rx) = mpsc::unbounded_channel::<String>();
    let session_id = uuid_v4_simple();
    if let Ok(mut map) = sessions.lock() {
        map.insert(session_id.clone(), tx);
    }

    let sessions_cleanup = Arc::clone(sessions);
    let sid_cleanup = session_id.clone();

    // Send the endpoint event
    let endpoint = format!("/message?session_id={session_id}");
    let stream = async_stream::stream! {
        yield Ok(Event::default().event("endpoint").data(endpoint));
        while let Some(msg) = rx.recv().await {
            yield Ok(Event::default().event("message").data(msg));
        }
        if let Ok(mut map) = sessions_cleanup.lock() {
            map.remove(&sid_cleanup);
        }
    };

    Sse::new(stream)
}

async fn message_handler(
    state: axum::extract::State<(ServerState, Sessions)>,
    query: Query<MessageQuery>,
    body: String,
) -> String {
    let (state, sessions) = &*state;

    let req: JsonRpcRequest = if let Ok(r) = serde_json::from_str(&body) {
        r
    } else {
        let err = JsonRpcResponse::invalid_request(None, "Invalid JSON-RPC");
        return serialize_response(&err);
    };

    let resp = protocol::handle_request(state, &req).await;
    let out = serialize_response(&resp);

    // If there's a session_id, send the response only to that session's SSE stream
    if let Some(sid) = &query.session_id
        && let Ok(map) = sessions.lock()
        && let Some(tx) = map.get(sid)
    {
        let _ = tx.send(out.clone());
    }

    out
}

const SERIALIZE_ERROR_FALLBACK: &str = r#"{"jsonrpc":"2.0","id":null,"error":{"code":-32603,"message":"Failed to serialize response"}}"#;

fn serialize_response(resp: &JsonRpcResponse) -> String {
    serde_json::to_string(resp).unwrap_or_else(|_| SERIALIZE_ERROR_FALLBACK.to_string())
}

fn uuid_v4_simple() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    format!("{:016x}{:016x}", now.as_secs(), now.subsec_nanos())
}
