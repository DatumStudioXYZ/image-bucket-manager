use std::sync::Arc;

use image_uploader::{AwsS3Client, BucketClient, UploadPayload};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Shared state for the MCP server.
#[derive(Clone)]
pub struct ServerState {
    pub client: Arc<AwsS3Client>,
}

impl ServerState {
    pub fn new(client: AwsS3Client) -> Self {
        Self {
            client: Arc::new(client),
        }
    }
}

// ── JSON-RPC types ────────────────────────────────────────────────

#[derive(Deserialize)]
pub struct JsonRpcRequest {
    pub id: Option<Value>,
    pub method: String,
    #[serde(default)]
    pub params: Value,
}

#[derive(Serialize)]
pub struct JsonRpcResponse {
    pub jsonrpc: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<JsonRpcError>,
}

#[derive(Serialize)]
pub struct JsonRpcError {
    pub code: i32,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

impl JsonRpcResponse {
    pub fn success(id: Option<Value>, result: Value) -> Self {
        Self {
            jsonrpc: "2.0".into(),
            id,
            result: Some(result),
            error: None,
        }
    }

    pub fn error(id: Option<Value>, code: i32, message: String) -> Self {
        Self {
            jsonrpc: "2.0".into(),
            id,
            result: None,
            error: Some(JsonRpcError {
                code,
                message,
                data: None,
            }),
        }
    }

    pub fn invalid_request(id: Option<Value>, msg: &str) -> Self {
        Self::error(id, -32600, msg.to_string())
    }

    pub fn method_not_found(id: Option<Value>, method: &str) -> Self {
        Self::error(id, -32601, format!("Method not found: {method}"))
    }

    pub fn internal_error(id: Option<Value>, msg: &str) -> Self {
        Self::error(id, -32603, msg.to_string())
    }
}

// ── MCP method definitions ────────────────────────────────────────

#[derive(Serialize)]
pub struct InitializeResult {
    pub protocol_version: String,
    pub capabilities: Capabilities,
    pub server_info: ServerInfo,
}

#[derive(Serialize)]
pub struct Capabilities {
    pub resources: ResourcesCap,
    pub tools: ToolsCap,
}

#[derive(Serialize)]
pub struct ResourcesCap {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subscribe: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub list_changed: Option<bool>,
}

#[derive(Serialize)]
pub struct ToolsCap {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub list_changed: Option<bool>,
}

#[derive(Serialize)]
pub struct ServerInfo {
    pub name: String,
    pub version: String,
}

#[derive(Serialize)]
pub struct Resource {
    pub uri: String,
    pub name: String,
    pub description: String,
    pub mime_type: String,
}

#[derive(Serialize)]
pub struct ResourceContents {
    pub uri: String,
    pub mime_type: String,
    pub text: String,
}

#[derive(Serialize)]
pub struct ToolDefinition {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
}

#[derive(Serialize)]
pub struct ToolResult {
    pub content: Vec<ToolContent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_error: Option<bool>,
}

#[derive(Serialize)]
pub struct ToolContent {
    #[serde(rename = "type")]
    pub content_type: String,
    pub text: String,
}

// ── Handler dispatch ──────────────────────────────────────────────

pub fn handle_request(state: &ServerState, req: JsonRpcRequest) -> JsonRpcResponse {
    let id = req.id.clone();
    match req.method.as_str() {
        "initialize" => handle_initialize(id),
        "resources/list" => list_resources(id),
        "resources/read" => handle_read_resource(id, state, &req.params),
        "tools/list" => list_tools(id),
        "tools/call" => handle_tool_call(id, state, &req.params),
        _ => JsonRpcResponse::method_not_found(id, &req.method),
    }
}

fn handle_initialize(id: Option<Value>) -> JsonRpcResponse {
    let result = InitializeResult {
        protocol_version: "2024-11-05".into(),
        capabilities: Capabilities {
            resources: ResourcesCap {
                subscribe: None,
                list_changed: None,
            },
            tools: ToolsCap { list_changed: None },
        },
        server_info: ServerInfo {
            name: "image-bucket-mcp".into(),
            version: "0.0.0-alpha1".into(),
        },
    };
    match serde_json::to_value(result) {
        Ok(value) => JsonRpcResponse::success(id, value),
        Err(_) => JsonRpcResponse::internal_error(id, "Failed to serialize initialize result"),
    }
}

fn list_resources(id: Option<Value>) -> JsonRpcResponse {
    let resources = vec![
        Resource {
            uri: "image-bucket://catalog".into(),
            name: "Image Catalog".into(),
            description: "Central YAML catalog of all images (picture.yml)".into(),
            mime_type: "application/json".into(),
        },
        Resource {
            uri: "image-bucket://catalog.yaml".into(),
            name: "Image Catalog (YAML)".into(),
            description: "Raw YAML catalog of all images".into(),
            mime_type: "text/yaml".into(),
        },
    ];
    let result = serde_json::json!({ "resources": resources });
    JsonRpcResponse::success(id, result)
}

fn handle_read_resource(id: Option<Value>, state: &ServerState, params: &Value) -> JsonRpcResponse {
    let uri = match params.get("uri").and_then(|v| v.as_str()) {
        Some(u) => u,
        None => return JsonRpcResponse::invalid_request(id, "Missing uri"),
    };

    let result = tokio::task::block_in_place(|| {
        let rt = tokio::runtime::Handle::current();
        rt.block_on(read_resource_inner(state, uri))
    });

    match result {
        Ok(text) => {
            let contents = ResourceContents {
                uri: uri.to_string(),
                mime_type: if uri.ends_with(".yaml") {
                    "text/yaml".into()
                } else {
                    "application/json".into()
                },
                text,
            };
            JsonRpcResponse::success(id, serde_json::json!({ "contents": [contents] }))
        }
        Err(e) => JsonRpcResponse::internal_error(id, &e),
    }
}

async fn read_resource_inner(state: &ServerState, uri: &str) -> Result<String, String> {
    match uri {
        "image-bucket://catalog" | "image-bucket://catalog.yaml" => {
            match state.client.get_object("picture.yml").await {
                Ok(Some(bytes)) => {
                    if uri == "image-bucket://catalog" {
                        // Return as JSON
                        let records: Vec<serde_json::Value> =
                            serde_yaml::from_slice(&bytes).map_err(|e| e.to_string())?;
                        serde_json::to_string_pretty(&records).map_err(|e| e.to_string())
                    } else {
                        String::from_utf8(bytes).map_err(|e| e.to_string())
                    }
                }
                Ok(None) => Err("Catalog not found (no picture.yml in bucket)".into()),
                Err(e) => Err(e.to_string()),
            }
        }
        other => {
            // Try: image-bucket://{name}/metadata
            if let Some(base_name) = other
                .strip_prefix("image-bucket://")
                .and_then(|s| s.strip_suffix("/metadata"))
            {
                let key = format!("{base_name}.json");
                match state.client.get_object(&key).await {
                    Ok(Some(bytes)) => String::from_utf8(bytes).map_err(|e| e.to_string()),
                    Ok(None) => Err(format!("No metadata found for '{base_name}'")),
                    Err(e) => Err(e.to_string()),
                }
            } else {
                Err(format!("Unknown resource: {other}"))
            }
        }
    }
}

fn list_tools(id: Option<Value>) -> JsonRpcResponse {
    let tools = vec![
        ToolDefinition {
            name: "list_images".into(),
            description: "List all images in the bucket catalog".into(),
            input_schema: serde_json::json!({
                "type": "object",
                "properties": {},
                "required": []
            }),
        },
        ToolDefinition {
            name: "get_image_info".into(),
            description: "Get metadata for a specific image by base name".into(),
            input_schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "base_name": {
                        "type": "string",
                        "description": "Base name of the image (file stem without extension)"
                    }
                },
                "required": ["base_name"]
            }),
        },
        ToolDefinition {
            name: "search_images".into(),
            description: "Search images in the catalog by base name".into(),
            input_schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "query": {
                        "type": "string",
                        "description": "Search query to match against base names"
                    }
                },
                "required": ["query"]
            }),
        },
        ToolDefinition {
            name: "resolve_wiki_link".into(),
            description: "Resolve a wiki link like [[base_name]] to available image variants".into(),
            input_schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "link": {
                        "type": "string",
                        "description": "Wiki link in the format [[base_name]] or [[base_name|size]]"
                    }
                },
                "required": ["link"]
            }),
        },
        ToolDefinition {
            name: "download_image".into(),
            description: "Download an image variant as base64-encoded data".into(),
            input_schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "base_name": {
                        "type": "string",
                        "description": "Base name of the image"
                    },
                    "size": {
                        "type": "string",
                        "description": "Size variant (original, large, medium, etc.)",
                        "default": "original"
                    },
                    "format": {
                        "type": "string",
                        "description": "Image format (avif, webp)",
                        "default": "webp"
                    }
                },
                "required": ["base_name"]
            }),
        },
    ];
    JsonRpcResponse::success(id, serde_json::json!({ "tools": tools }))
}

fn handle_tool_call(
    id: Option<Value>,
    state: &ServerState,
    params: &Value,
) -> JsonRpcResponse {
    let name = match params.get("name").and_then(|v| v.as_str()) {
        Some(n) => n,
        None => return JsonRpcResponse::invalid_request(id, "Missing tool name"),
    };
    let arguments = params.get("arguments").cloned().unwrap_or(Value::Null);

    let result = tokio::task::block_in_place(|| {
        let rt = tokio::runtime::Handle::current();
        rt.block_on(call_tool(state, name, arguments))
    });

    match result {
        Ok(tool_result) => match serde_json::to_value(tool_result) {
            Ok(value) => JsonRpcResponse::success(id, value),
            Err(_) => JsonRpcResponse::internal_error(id, "Failed to serialize tool result"),
        },
        Err(e) => JsonRpcResponse::internal_error(id, &e),
    }
}

async fn call_tool(state: &ServerState, name: &str, args: Value) -> Result<ToolResult, String> {
    match name {
        "list_images" => {
            let bytes = state
                .client
                .get_object("picture.yml")
                .await
                .map_err(|e| e.to_string())?;
            let records: Vec<serde_json::Value> = match bytes {
                Some(b) => serde_yaml::from_slice(&b).map_err(|e| e.to_string())?,
                None => Vec::new(),
            };
            let text = serde_json::to_string_pretty(&records).map_err(|e| e.to_string())?;
            Ok(ToolResult {
                content: vec![ToolContent {
                    content_type: "text".into(),
                    text,
                }],
                is_error: None,
            })
        }
        "get_image_info" => {
            let base_name = args
                .get("base_name")
                .and_then(|v| v.as_str())
                .ok_or("Missing base_name")?;
            let key = format!("{base_name}.json");
            let bytes = state
                .client
                .get_object(&key)
                .await
                .map_err(|e| e.to_string())?
                .ok_or_else(|| format!("No metadata found for '{base_name}'"))?;
            let payload: UploadPayload =
                serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
            let text = serde_json::to_string_pretty(&payload).map_err(|e| e.to_string())?;
            Ok(ToolResult {
                content: vec![ToolContent {
                    content_type: "text".into(),
                    text,
                }],
                is_error: None,
            })
        }
        "search_images" => {
            let query = args
                .get("query")
                .and_then(|v| v.as_str())
                .ok_or("Missing query")?;
            let query_lower = query.to_lowercase();
            let bytes = state
                .client
                .get_object("picture.yml")
                .await
                .map_err(|e| e.to_string())?;
            let records: Vec<serde_json::Value> = match bytes {
                Some(b) => serde_yaml::from_slice(&b).map_err(|e| e.to_string())?,
                None => Vec::new(),
            };
            let matched: Vec<_> = records
                .into_iter()
                .filter(|r| {
                    r.get("base_name")
                        .and_then(|v| v.as_str())
                        .map(|n| n.to_lowercase().contains(&query_lower))
                        .unwrap_or(false)
                })
                .collect();
            let text = serde_json::to_string_pretty(&matched).map_err(|e| e.to_string())?;
            Ok(ToolResult {
                content: vec![ToolContent {
                    content_type: "text".into(),
                    text,
                }],
                is_error: None,
            })
        }
        "resolve_wiki_link" => {
            let link = args
                .get("link")
                .and_then(|v| v.as_str())
                .ok_or("Missing link")?;
            // Parse wiki link syntax
            let base_name = link
                .trim_start_matches("[[")
                .trim_end_matches("]]")
                .split('|')
                .next()
                .unwrap_or(link);
            let key = format!("{base_name}.json");
            match state.client.get_object(&key).await {
                Ok(Some(bytes)) => {
                    let payload: UploadPayload =
                        serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                    let sizes: Vec<String> = {
                        let mut s: Vec<_> = payload
                            .images
                            .iter()
                            .map(|i| i.size.clone())
                            .collect();
                        s.sort();
                        s.dedup();
                        s
                    };
                    let formats: Vec<String> = {
                        let mut f: Vec<_> = payload
                            .images
                            .iter()
                            .map(|i| i.format.clone())
                            .collect();
                        f.sort();
                        f.dedup();
                        f
                    };
                    let text = serde_json::to_string_pretty(&serde_json::json!({
                        "base_name": base_name,
                        "available_sizes": sizes,
                        "available_formats": formats,
                        "variants": payload.images,
                    }))
                    .map_err(|e| e.to_string())?;
                    Ok(ToolResult {
                        content: vec![ToolContent {
                            content_type: "text".into(),
                            text,
                        }],
                        is_error: None,
                    })
                }
                Ok(None) => Ok(ToolResult {
                    content: vec![ToolContent {
                        content_type: "text".into(),
                        text: format!("No image found for '{}'", base_name),
                    }],
                    is_error: Some(true),
                }),
                Err(e) => Err(e.to_string()),
            }
        }
        "download_image" => {
            let base_name = args
                .get("base_name")
                .and_then(|v| v.as_str())
                .ok_or("Missing base_name")?;
            let size = args
                .get("size")
                .and_then(|v| v.as_str())
                .unwrap_or("original");
            let format = args
                .get("format")
                .and_then(|v| v.as_str())
                .unwrap_or("webp");
            let key = format!("{base_name}-{size}.{format}");
            let data = state
                .client
                .get_object(&key)
                .await
                .map_err(|e| e.to_string())?
                .ok_or_else(|| format!("No image found for '{base_name}-{size}.{format}'"))?;
            let b64 = base64_encode(&data);
            let mime = if format == "avif" {
                "image/avif"
            } else {
                "image/webp"
            };
            let text = serde_json::to_string_pretty(&serde_json::json!({
                "data": b64,
                "mime_type": mime,
                "key": key,
            }))
            .map_err(|e| e.to_string())?;
            Ok(ToolResult {
                content: vec![ToolContent {
                    content_type: "text".into(),
                    text,
                }],
                is_error: None,
            })
        }
        _ => Err(format!("Unknown tool: {name}")),
    }
}

fn base64_encode(data: &[u8]) -> String {
    const CHARS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut result = String::with_capacity(data.len() * 4 / 3 + 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        result.push(CHARS[((triple >> 18) & 0x3F) as usize] as char);
        result.push(CHARS[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            result.push(CHARS[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            result.push('=');
        }
        if chunk.len() > 2 {
            result.push(CHARS[(triple & 0x3F) as usize] as char);
        } else {
            result.push('=');
        }
    }
    result
}
