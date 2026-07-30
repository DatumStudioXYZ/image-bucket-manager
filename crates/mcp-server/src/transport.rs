use std::convert::Infallible;
use std::sync::Arc;

use axum::{
    extract::Query,
    response::sse::{Event, Sse},
    routing::{get, post},
    Router,
};
use futures_util::stream::Stream;
use serde::Deserialize;
use tokio::sync::broadcast;
use tower_http::cors::CorsLayer;

use crate::protocol::{self, JsonRpcRequest, JsonRpcResponse, ServerState};

// ── Stdio transport ───────────────────────────────────────────────

pub async fn run_stdio_transport(state: ServerState) {
    let stdin = tokio::io::BufReader::new(tokio::io::stdin());
    use tokio::io::AsyncBufReadExt;
    let mut lines = stdin.lines();

    while let Ok(Some(line)) = lines.next_line().await {
        if line.trim().is_empty() {
            continue;
        }
        let req: JsonRpcRequest = match serde_json::from_str(&line) {
            Ok(r) => r,
            Err(e) => {
                let err = JsonRpcResponse::invalid_request(None, &format!("Parse error: {e}"));
                let out = serde_json::to_string(&err).unwrap();
                println!("{out}");
                continue;
            }
        };
        let resp = protocol::handle_request(&state, req);
        let out = serde_json::to_string(&resp).unwrap();
        println!("{out}");
    }
}

// ── HTTP+SSE transport ────────────────────────────────────────────

#[derive(Deserialize)]
struct MessageQuery {
    session_id: Option<String>,
}

pub async fn run_http_transport(state: ServerState, port: u16) {
    let (tx, _) = broadcast::channel::<String>(128);
    let tx = Arc::new(tx);

    let app = Router::new()
        .route("/sse", get(sse_handler))
        .route("/message", post(message_handler))
        .layer(CorsLayer::permissive())
        .with_state((state, tx));

    let addr = format!("0.0.0.0:{port}");
    eprintln!("MCP HTTP server listening on {addr}");
    let listener = tokio::net::TcpListener::bind(&addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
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
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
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

    let req: JsonRpcRequest = match serde_json::from_str(&body) {
        Ok(r) => r,
        Err(_) => {
            let err = JsonRpcResponse::invalid_request(None, "Invalid JSON-RPC");
            return serde_json::to_string(&err).unwrap();
        }
    };

    let resp = protocol::handle_request(state, req);
    let out = serde_json::to_string(&resp).unwrap();

    // If there's a session_id, send the response via SSE
    if let Some(_sid) = &query.session_id {
        let _ = tx.send(out.clone());
    }

    out
}

fn uuid_v4_simple() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    format!("{:016x}{:016x}", now.as_secs(), now.subsec_nanos())
}
