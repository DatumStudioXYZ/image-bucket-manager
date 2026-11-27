use std::sync::Arc;

#[cfg(test)]
use image_bucket_core::Result as CoreResult;
use image_bucket_core::UploadPayload;
use image_bucket_uploader::{AwsS3Client, BucketClient};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Shared state for the MCP server.
pub struct ServerState<C: BucketClient = AwsS3Client> {
    pub client: Arc<C>,
}

impl<C: BucketClient> Clone for ServerState<C> {
    fn clone(&self) -> Self {
        Self {
            client: Arc::clone(&self.client),
        }
    }
}

impl<C: BucketClient> ServerState<C> {
    pub fn new(client: C) -> Self {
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
#[serde(rename_all = "camelCase")]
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
#[serde(rename_all = "camelCase")]
pub struct ResourcesCap {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subscribe: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub list_changed: Option<bool>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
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
#[serde(rename_all = "camelCase")]
pub struct Resource {
    pub uri: String,
    pub name: String,
    pub description: String,
    pub mime_type: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceContents {
    pub uri: String,
    pub mime_type: String,
    pub text: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolDefinition {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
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

pub async fn handle_request<C: BucketClient>(
    state: &ServerState<C>,
    req: &JsonRpcRequest,
) -> JsonRpcResponse {
    let id = req.id.clone();
    match req.method.as_str() {
        "initialize" => handle_initialize(id),
        "resources/list" => list_resources(id),
        "resources/read" => handle_read_resource(id, state, &req.params).await,
        "tools/list" => list_tools(id),
        "tools/call" => handle_tool_call(id, state, &req.params).await,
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

async fn handle_read_resource<C: BucketClient>(
    id: Option<Value>,
    state: &ServerState<C>,
    params: &Value,
) -> JsonRpcResponse {
    let Some(uri) = params.get("uri").and_then(|v| v.as_str()) else {
        return JsonRpcResponse::invalid_request(id, "Missing uri");
    };

    match read_resource_inner(state, uri).await {
        Ok(text) => {
            let contents = ResourceContents {
                uri: uri.to_string(),
                mime_type: if std::path::Path::new(uri)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("yaml"))
                {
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

async fn read_resource_inner<C: BucketClient>(
    state: &ServerState<C>,
    uri: &str,
) -> Result<String, String> {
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
            description: "Resolve a wiki link like [[base_name]] to available image variants"
                .into(),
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

async fn handle_tool_call<C: BucketClient>(
    id: Option<Value>,
    state: &ServerState<C>,
    params: &Value,
) -> JsonRpcResponse {
    let Some(name) = params.get("name").and_then(|v| v.as_str()) else {
        return JsonRpcResponse::invalid_request(id, "Missing tool name");
    };
    let arguments = params.get("arguments").cloned().unwrap_or(Value::Null);

    match call_tool(state, name, arguments).await {
        Ok(tool_result) => match serde_json::to_value(tool_result) {
            Ok(value) => JsonRpcResponse::success(id, value),
            Err(_) => JsonRpcResponse::internal_error(id, "Failed to serialize tool result"),
        },
        Err(e) => JsonRpcResponse::internal_error(id, &e),
    }
}

async fn call_tool<C: BucketClient>(
    state: &ServerState<C>,
    name: &str,
    args: Value,
) -> Result<ToolResult, String> {
    match name {
        "list_images" => tool_list_images(state).await,
        "get_image_info" => tool_get_image_info(state, &args).await,
        "search_images" => tool_search_images(state, &args).await,
        "resolve_wiki_link" => tool_resolve_wiki_link(state, &args).await,
        "download_image" => tool_download_image(state, &args).await,
        _ => Err(format!("Unknown tool: {name}")),
    }
}

async fn tool_list_images<C: BucketClient>(state: &ServerState<C>) -> Result<ToolResult, String> {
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

async fn tool_get_image_info<C: BucketClient>(
    state: &ServerState<C>,
    args: &Value,
) -> Result<ToolResult, String> {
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
    let payload: UploadPayload = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    let text = serde_json::to_string_pretty(&payload).map_err(|e| e.to_string())?;
    Ok(ToolResult {
        content: vec![ToolContent {
            content_type: "text".into(),
            text,
        }],
        is_error: None,
    })
}

async fn tool_search_images<C: BucketClient>(
    state: &ServerState<C>,
    args: &Value,
) -> Result<ToolResult, String> {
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
                .is_some_and(|n| n.to_lowercase().contains(&query_lower))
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

async fn tool_resolve_wiki_link<C: BucketClient>(
    state: &ServerState<C>,
    args: &Value,
) -> Result<ToolResult, String> {
    let link = args
        .get("link")
        .and_then(|v| v.as_str())
        .ok_or("Missing link")?;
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
                let mut s: Vec<_> = payload.images.iter().map(|i| i.size.clone()).collect();
                s.sort();
                s.dedup();
                s
            };
            let formats: Vec<String> = {
                let mut f: Vec<_> = payload.images.iter().map(|i| i.format.clone()).collect();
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
                text: format!("No image found for '{base_name}'"),
            }],
            is_error: Some(true),
        }),
        Err(e) => Err(e.to_string()),
    }
}

async fn tool_download_image<C: BucketClient>(
    state: &ServerState<C>,
    args: &Value,
) -> Result<ToolResult, String> {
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

fn base64_encode(data: &[u8]) -> String {
    const CHARS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut result = String::with_capacity(data.len() * 4 / 3 + 4);
    for chunk in data.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = u32::from(chunk.get(1).copied().unwrap_or(0));
        let b2 = u32::from(chunk.get(2).copied().unwrap_or(0));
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::Mutex;

    struct MockClient {
        objects: Mutex<HashMap<String, Vec<u8>>>,
    }

    impl MockClient {
        fn with_objects(entries: Vec<(&str, Vec<u8>)>) -> Self {
            let map = entries
                .into_iter()
                .map(|(k, v)| (k.to_string(), v))
                .collect();
            Self {
                objects: Mutex::new(map),
            }
        }
    }

    impl BucketClient for MockClient {
        async fn upload(&self, key: &str, data: Vec<u8>) -> CoreResult<()> {
            self.objects.lock().unwrap().insert(key.to_string(), data);
            Ok(())
        }

        async fn object_exists(&self, key: &str) -> CoreResult<bool> {
            Ok(self.objects.lock().unwrap().contains_key(key))
        }

        async fn get_object(&self, key: &str) -> CoreResult<Option<Vec<u8>>> {
            Ok(self.objects.lock().unwrap().get(key).cloned())
        }

        async fn delete_object(&self, key: &str) -> CoreResult<()> {
            self.objects.lock().unwrap().remove(key);
            Ok(())
        }

        async fn list_objects(&self, prefix: &str) -> CoreResult<Vec<String>> {
            Ok(self
                .objects
                .lock()
                .unwrap()
                .keys()
                .filter(|k| k.starts_with(prefix))
                .cloned()
                .collect())
        }

        fn bucket(&self) -> &str {
            "test-bucket"
        }
    }

    #[tokio::test]
    async fn test_initialize_uses_camel_case() {
        let state = ServerState::new(MockClient::with_objects(vec![]));
        let req = JsonRpcRequest {
            id: Some(serde_json::json!(1)),
            method: "initialize".into(),
            params: Value::Null,
        };
        let resp = handle_request(&state, &req).await;
        let result = resp.result.expect("initialize should succeed");
        assert_eq!(result["protocolVersion"], "2024-11-05");
        assert_eq!(result["serverInfo"]["name"], "image-bucket-mcp");
        assert!(result.get("protocol_version").is_none());
    }

    #[tokio::test]
    async fn test_tools_list_uses_camel_case() {
        let state = ServerState::new(MockClient::with_objects(vec![]));
        let req = JsonRpcRequest {
            id: Some(serde_json::json!(2)),
            method: "tools/list".into(),
            params: Value::Null,
        };
        let resp = handle_request(&state, &req).await;
        let result = resp.result.expect("tools/list should succeed");
        let tools = result["tools"].as_array().expect("tools array");
        assert_eq!(tools.len(), 5);
        assert!(tools[0].get("inputSchema").is_some());
        assert!(tools[0].get("input_schema").is_none());
    }

    #[tokio::test]
    async fn test_search_images_tool() {
        let yaml = b"- base_name: hero_banner\n  hash: ABCDEF1234\n- base_name: avatar\n  hash: 1234567890\n";
        let state = ServerState::new(MockClient::with_objects(vec![(
            "picture.yml",
            yaml.to_vec(),
        )]));
        let req = JsonRpcRequest {
            id: Some(serde_json::json!(3)),
            method: "tools/call".into(),
            params: serde_json::json!({
                "name": "search_images",
                "arguments": { "query": "hero" }
            }),
        };
        let resp = handle_request(&state, &req).await;
        let result = resp.result.expect("search_images should succeed");
        let text = result["content"][0]["text"].as_str().expect("text content");
        assert!(text.contains("hero_banner"));
        assert!(!text.contains("avatar"));
    }

    #[tokio::test]
    async fn test_resources_list_and_read() {
        let yaml = b"- base_name: hero\n  hash: ABCDEF1234\n";
        let meta = br#"{"original_hash":"ABCDEF1234","images":[{"key":"hero-original.webp","size":"original","format":"webp"}]}"#;
        let state = ServerState::new(MockClient::with_objects(vec![
            ("picture.yml", yaml.to_vec()),
            ("hero.json", meta.to_vec()),
        ]));

        let list_resp = handle_request(
            &state,
            &JsonRpcRequest {
                id: Some(serde_json::json!(4)),
                method: "resources/list".into(),
                params: Value::Null,
            },
        )
        .await;
        let resources = list_resp.result.unwrap()["resources"]
            .as_array()
            .unwrap()
            .clone();
        assert_eq!(resources.len(), 2);
        assert_eq!(resources[0]["mimeType"], "application/json");
        assert!(resources[0].get("mime_type").is_none());

        let read_resp = handle_request(
            &state,
            &JsonRpcRequest {
                id: Some(serde_json::json!(5)),
                method: "resources/read".into(),
                params: serde_json::json!({ "uri": "image-bucket://hero/metadata" }),
            },
        )
        .await;
        let contents = &read_resp.result.unwrap()["contents"][0];
        assert_eq!(contents["mimeType"], "application/json");
        assert!(contents["text"].as_str().unwrap().contains("ABCDEF1234"));
    }

    #[tokio::test]
    async fn test_resolve_wiki_link_and_download_image() {
        let meta = br#"{"original_hash":"ABCDEF1234","images":[{"key":"hero-original.webp","size":"original","format":"webp"}]}"#;
        let state = ServerState::new(MockClient::with_objects(vec![
            ("hero.json", meta.to_vec()),
            ("hero-original.webp", b"abc".to_vec()),
        ]));

        let ok_resp = handle_request(
            &state,
            &JsonRpcRequest {
                id: Some(serde_json::json!(6)),
                method: "tools/call".into(),
                params: serde_json::json!({
                    "name": "resolve_wiki_link",
                    "arguments": { "link": "[[hero|original]]" }
                }),
            },
        )
        .await;
        let text = ok_resp.result.unwrap()["content"][0]["text"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(text.contains("hero-original.webp"));

        let missing_resp = handle_request(
            &state,
            &JsonRpcRequest {
                id: Some(serde_json::json!(7)),
                method: "tools/call".into(),
                params: serde_json::json!({
                    "name": "resolve_wiki_link",
                    "arguments": { "link": "[[missing]]" }
                }),
            },
        )
        .await;
        let missing_res = missing_resp.result.unwrap();
        assert_eq!(missing_res["isError"], true);
        assert!(missing_res.get("is_error").is_none());

        let dl_resp = handle_request(
            &state,
            &JsonRpcRequest {
                id: Some(serde_json::json!(8)),
                method: "tools/call".into(),
                params: serde_json::json!({
                    "name": "download_image",
                    "arguments": { "base_name": "hero" }
                }),
            },
        )
        .await;
        let dl_text = dl_resp.result.unwrap()["content"][0]["text"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(dl_text.contains("\"YWJj\""));
        assert!(dl_text.contains("image/webp"));
    }
}
