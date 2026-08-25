use std::convert::Infallible;
use std::error::Error;
use std::sync::Arc;

use axum::{
    Router,
    extract::Query,
    response::sse::{Event, Sse},
    routing::{get, post},
};
use futures_util::stream::Stream;
use serde::Deserialize;
use tokio::io::AsyncBufReadExt;
use tokio::sync::broadcast;
use tower_http::cors::CorsLayer;

use crate::protocol::{self, JsonRpcRequest, JsonRpcResponse, ServerState};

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
        let resp = protocol::handle_request(&state, &req);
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
    let (tx, _) = broadcast::channel::<String>(128);
    let tx = Arc::new(tx);

    let app = Router::new()
        .route("/sse", get(sse_handler))
        .route("/message", post(message_handler))
        .layer(CorsLayer::permissive())
        .with_state((state, tx));

    let addr = format!("0.0.0.0:{port}");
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
    state: axum::extract::State<(ServerState, Arc<broadcast::Sender<String>>)>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let (_, tx) = &*state;
    let rx = tx.subscribe();
    let session_id = uuid_v4_simple();

    // Send the endpoint event
    let endpoint = format!("/message?session_id={session_id}");
    let stream = async_stream::stream! {
        yield Ok(Event::default().event("endpoint").data(endpoint));
        let mut rx = rx;
        loop {
            match rx.recv().await {
                Ok(msg) => {
                    yield Ok(Event::default().event("message").data(msg));
                }
                Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    };

    Sse::new(stream)
}

async fn message_handler(
    state: axum::extract::State<(ServerState, Arc<broadcast::Sender<String>>)>,
    query: Query<MessageQuery>,
    body: String,
) -> String {
    let (state, tx) = &*state;

    let req: JsonRpcRequest = if let Ok(r) = serde_json::from_str(&body) {
        r
    } else {
        let err = JsonRpcResponse::invalid_request(None, "Invalid JSON-RPC");
        return serialize_response(&err);
    };

    let resp = protocol::handle_request(state, &req);
    let out = serialize_response(&resp);

    // If there's a session_id, send the response via SSE
    if let Some(_sid) = &query.session_id {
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
