use std::{borrow::Cow, io, sync::Arc};

use async_trait::async_trait;
use rmcp::{
    ErrorData, ServerHandler,
    model::{
        CallToolRequestParams, CallToolResult, Content, ErrorCode, Implementation, JsonObject,
        ListToolsResult, PaginatedRequestParams, ProtocolVersion, ServerCapabilities, ServerInfo,
        Tool, ToolAnnotations,
    },
    serve_server,
    service::{MaybeSendFuture, RequestContext, RoleServer},
    transport,
};
use serde_json::{Value, json};

use crate::mcp::{
    contract::{
        MCP_PROTOCOL_VERSION, TOOL_LIST_LIBRARIES, TOOL_READ, TOOL_SEARCH, tool_definitions,
        validate_tool_arguments,
    },
    error::{McpErrorKind, error_value},
};

#[derive(Clone, Debug)]
pub struct PolydocsMcpServer<B> {
    backend: B,
}

impl<B> PolydocsMcpServer<B> {
    pub fn new(backend: B) -> Self {
        Self { backend }
    }
}

impl<B> PolydocsMcpServer<B>
where
    B: McpBackend,
{
    pub async fn handle_json_rpc(&self, request: Value) -> Value {
        let id = request.get("id").cloned().unwrap_or(Value::Null);
        match request.get("method").and_then(Value::as_str) {
            Some("initialize") => success(
                id,
                json!({
                    "protocolVersion": MCP_PROTOCOL_VERSION,
                    "capabilities": {
                        "tools": {}
                    },
                    "serverInfo": {
                        "name": "polydocs",
                        "version": env!("CARGO_PKG_VERSION")
                    }
                }),
            ),
            Some("tools/list") => success(id, json!({ "tools": tool_definitions() })),
            Some("tools/call") => self.handle_tool_call(id, request.get("params")).await,
            Some(method) => error_value(
                id,
                McpErrorKind::MethodNotFound,
                format!("unsupported method: {method}"),
            ),
            None => error_value(id, McpErrorKind::InvalidParams, "method is required"),
        }
    }

    async fn handle_tool_call(&self, id: Value, params: Option<&Value>) -> Value {
        let Some(params) = params.and_then(Value::as_object) else {
            return error_value(id, McpErrorKind::InvalidParams, "params must be an object");
        };
        let Some(name) = params.get("name").and_then(Value::as_str) else {
            return error_value(id, McpErrorKind::InvalidParams, "tool name is required");
        };
        let arguments = params
            .get("arguments")
            .cloned()
            .unwrap_or_else(|| json!({}));

        if let Err(reason) = validate_tool_arguments(name, &arguments) {
            return error_value(id, McpErrorKind::InvalidParams, reason);
        }

        let output = match name {
            TOOL_SEARCH => self.backend.search(arguments).await,
            TOOL_READ => self.backend.read(arguments).await,
            TOOL_LIST_LIBRARIES => self.backend.list_libraries(arguments).await,
            _ => Err(BackendFailure {
                kind: McpErrorKind::InvalidParams,
                detail: format!("unknown tool: {name}"),
            }),
        };

        match output {
            Ok(payload) => success(id, tool_result(payload)),
            Err(error) => error_value(id, error.kind, error.detail),
        }
    }
}

#[async_trait]
pub trait McpBackend: Clone + Send + Sync + 'static {
    async fn search(&self, arguments: Value) -> Result<Value, BackendFailure>;
    async fn read(&self, arguments: Value) -> Result<Value, BackendFailure>;
    async fn list_libraries(&self, arguments: Value) -> Result<Value, BackendFailure>;
}

#[derive(Clone, Debug)]
pub struct BackendFailure {
    pub kind: McpErrorKind,
    pub detail: String,
}

#[derive(Clone, Debug)]
pub struct InMemoryBackend {
    pub search_response: Value,
    pub read_response: Value,
    pub list_libraries_response: Value,
}

impl Default for InMemoryBackend {
    fn default() -> Self {
        Self {
            search_response: json!({ "results": [] }),
            read_response: json!({
                "library": "",
                "path": "",
                "title": "",
                "content": "",
                "url": "",
                "last_updated": "",
                "age_days": 0,
                "staleness_band": "fresh",
                "is_latest": true,
                "commits_behind": 0,
                "chunk_count": 0
            }),
            list_libraries_response: json!({ "libraries": [] }),
        }
    }
}

#[async_trait]
impl McpBackend for InMemoryBackend {
    async fn search(&self, _arguments: Value) -> Result<Value, BackendFailure> {
        Ok(self.search_response.clone())
    }

    async fn read(&self, _arguments: Value) -> Result<Value, BackendFailure> {
        Ok(self.read_response.clone())
    }

    async fn list_libraries(&self, _arguments: Value) -> Result<Value, BackendFailure> {
        Ok(self.list_libraries_response.clone())
    }
}

#[derive(Clone, Debug, Default)]
pub struct BootstrapBackend;

#[async_trait]
impl McpBackend for BootstrapBackend {
    async fn search(&self, _arguments: Value) -> Result<Value, BackendFailure> {
        Ok(json!({ "results": [] }))
    }

    async fn read(&self, _arguments: Value) -> Result<Value, BackendFailure> {
        Err(BackendFailure {
            kind: McpErrorKind::DocumentNotFound,
            detail: "No indexed document store is wired yet".to_string(),
        })
    }

    async fn list_libraries(&self, _arguments: Value) -> Result<Value, BackendFailure> {
        Ok(json!({ "libraries": [] }))
    }
}

/// Run the MCP server over stdio using the `BootstrapBackend` placeholder.
///
/// Deprecated: prefer `run_stdio_with_backend` for production use.
/// This function remains for backward compatibility during the transition.
#[deprecated(note = "use run_stdio_with_backend instead")]
pub async fn run_stdio() -> io::Result<()> {
    run_rmcp_stdio(BootstrapBackend)
        .await
        .map_err(io::Error::other)
}

/// Run the MCP server over stdio using the provided backend.
///
/// This is the production entry point. The caller (composition root) is
/// responsible for constructing the backend with real infrastructure.
pub async fn run_stdio_with_backend<B>(backend: B) -> io::Result<()>
where
    B: McpBackend,
{
    run_rmcp_stdio(backend).await.map_err(io::Error::other)
}

async fn run_rmcp_stdio<B>(backend: B) -> Result<(), Box<dyn std::error::Error + Send + Sync>>
where
    B: McpBackend,
{
    let service = RmcpPolydocsServer::new(backend);
    let running = serve_server(service, transport::stdio()).await?;
    running.waiting().await?;
    Ok(())
}

fn success(id: Value, result: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result
    })
}

fn tool_result(payload: Value) -> Value {
    json!({
        "content": [
            {
                "type": "text",
                "text": serde_json::to_string(&payload).expect("tool payload must serialize")
            }
        ]
    })
}

#[derive(Clone, Debug)]
pub struct RmcpPolydocsServer<B> {
    inner: PolydocsMcpServer<B>,
}

impl<B> RmcpPolydocsServer<B> {
    pub fn new(backend: B) -> Self {
        Self {
            inner: PolydocsMcpServer::new(backend),
        }
    }
}

impl<B> ServerHandler for RmcpPolydocsServer<B>
where
    B: McpBackend,
{
    fn get_info(&self) -> ServerInfo {
        ServerInfo::new(ServerCapabilities::builder().enable_tools().build())
            .with_protocol_version(ProtocolVersion::V_2025_11_25)
            .with_server_info(Implementation::new("polydocs", env!("CARGO_PKG_VERSION")))
            .with_instructions(
                "Use search first, then read a specific chunk or document only when needed.",
            )
    }

    fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> impl Future<Output = Result<ListToolsResult, ErrorData>> + MaybeSendFuture + '_ {
        std::future::ready(Ok(ListToolsResult::with_all_items(rmcp_tool_definitions())))
    }

    fn get_tool(&self, name: &str) -> Option<Tool> {
        rmcp_tool_definitions()
            .into_iter()
            .find(|tool| tool.name.as_ref() == name)
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResult, ErrorData> {
        let arguments = request
            .arguments
            .map(Value::Object)
            .unwrap_or_else(|| json!({}));
        validate_tool_arguments(&request.name, &arguments).map_err(rmcp_invalid_params)?;

        let output = match request.name.as_ref() {
            TOOL_SEARCH => self.inner.backend.search(arguments).await,
            TOOL_READ => self.inner.backend.read(arguments).await,
            TOOL_LIST_LIBRARIES => self.inner.backend.list_libraries(arguments).await,
            name => Err(BackendFailure {
                kind: McpErrorKind::MethodNotFound,
                detail: format!("unknown tool: {name}"),
            }),
        };

        output
            .map(|payload| {
                CallToolResult::success(vec![Content::text(
                    serde_json::to_string(&payload).expect("tool payload must serialize"),
                )])
            })
            .map_err(rmcp_backend_error)
    }
}

fn rmcp_tool_definitions() -> Vec<Tool> {
    tool_definitions()
        .into_iter()
        .map(|definition| {
            let name = definition["name"].as_str().expect("tool name").to_string();
            let description = definition["description"]
                .as_str()
                .expect("tool description")
                .to_string();
            let input_schema = value_to_json_object(definition["inputSchema"].clone());
            let output_schema = value_to_json_object(definition["outputSchema"].clone());

            Tool::new(name, description, input_schema)
                .with_raw_output_schema(Arc::new(output_schema))
                .with_annotations(
                    ToolAnnotations::new()
                        .read_only(true)
                        .destructive(false)
                        .idempotent(true)
                        .open_world(false),
                )
        })
        .collect()
}

fn value_to_json_object(value: Value) -> JsonObject {
    value.as_object().cloned().expect("schema must be object")
}

fn rmcp_invalid_params(detail: String) -> ErrorData {
    ErrorData::invalid_params(
        "Invalid params",
        Some(json!({
            "detail": detail
        })),
    )
}

fn rmcp_backend_error(error: BackendFailure) -> ErrorData {
    let mapped = crate::mcp::error::map_error(error.kind);
    ErrorData::new(
        ErrorCode(mapped.code),
        Cow::Borrowed(mapped.message),
        Some(json!({
            "polydocs_code": mapped.polydocs_code,
            "detail": error.detail
        })),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server() -> PolydocsMcpServer<InMemoryBackend> {
        PolydocsMcpServer::new(InMemoryBackend {
            search_response: json!({ "results": [{ "doc_id": 1, "content": "hit" }] }),
            read_response: json!({ "content": "full document" }),
            list_libraries_response: json!({ "libraries": [{ "name": "nextjs" }] }),
        })
    }

    #[tokio::test]
    async fn json_rpc_handler_covers_success_and_error_routes() {
        let server = server();

        let initialize = server
            .handle_json_rpc(json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize"
            }))
            .await;
        assert_eq!(
            initialize["result"]["protocolVersion"],
            MCP_PROTOCOL_VERSION
        );

        let tools = server
            .handle_json_rpc(json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/list"
            }))
            .await;
        assert_eq!(tools["result"]["tools"].as_array().expect("tools").len(), 3);

        let read = server
            .handle_json_rpc(json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": TOOL_READ,
                    "arguments": { "doc_id": 1 }
                }
            }))
            .await;
        assert_eq!(
            read["result"]["content"][0]["text"],
            serde_json::to_string(&json!({ "content": "full document" })).expect("json")
        );

        let list = server
            .handle_json_rpc(json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": {
                    "name": TOOL_LIST_LIBRARIES,
                    "arguments": {}
                }
            }))
            .await;
        assert_eq!(
            list["result"]["content"][0]["text"],
            serde_json::to_string(&json!({ "libraries": [{ "name": "nextjs" }] })).expect("json")
        );

        let missing_method = server.handle_json_rpc(json!({ "id": 5 })).await;
        assert_eq!(missing_method["error"]["code"], -32602);

        let unknown_method = server
            .handle_json_rpc(json!({
                "id": 6,
                "method": "resources/list"
            }))
            .await;
        assert_eq!(unknown_method["error"]["code"], -32601);

        let bad_params = server
            .handle_json_rpc(json!({
                "id": 7,
                "method": "tools/call",
                "params": []
            }))
            .await;
        assert_eq!(bad_params["error"]["code"], -32602);

        let missing_tool_name = server
            .handle_json_rpc(json!({
                "id": 8,
                "method": "tools/call",
                "params": {}
            }))
            .await;
        assert_eq!(missing_tool_name["error"]["code"], -32602);
    }

    #[test]
    fn rmcp_metadata_and_tool_contract_are_retrieval_only() {
        let server = RmcpPolydocsServer::new(InMemoryBackend::default());
        let info = server.get_info();
        assert_eq!(info.protocol_version, ProtocolVersion::V_2025_11_25);
        assert_eq!(info.server_info.name, "polydocs");
        assert!(
            info.instructions
                .expect("instructions")
                .contains("Use search first")
        );

        let search = server.get_tool(TOOL_SEARCH).expect("search tool");
        assert_eq!(search.name.as_ref(), TOOL_SEARCH);
        assert!(server.get_tool("add").is_none());

        let tools = rmcp_tool_definitions();
        assert_eq!(tools.len(), 3);
        assert!(tools.iter().all(|tool| {
            let annotations = tool.annotations.as_ref().expect("annotations");
            annotations.read_only_hint == Some(true)
                && annotations.destructive_hint == Some(false)
                && annotations.idempotent_hint == Some(true)
                && annotations.open_world_hint == Some(false)
        }));
    }

    #[test]
    fn rmcp_error_helpers_preserve_semantic_codes() {
        let invalid = rmcp_invalid_params("query is required".to_string());
        assert_eq!(invalid.code, ErrorCode::INVALID_PARAMS);
        assert_eq!(invalid.data.expect("data")["detail"], "query is required");

        let backend = rmcp_backend_error(BackendFailure {
            kind: McpErrorKind::DocumentNotFound,
            detail: "missing".to_string(),
        });
        assert_eq!(backend.code, ErrorCode(1002));
        assert_eq!(
            backend.data.expect("data")["polydocs_code"],
            "RESOURCE_NOT_FOUND"
        );
    }

    #[tokio::test]
    async fn bootstrap_backend_is_empty_until_composition_root_is_wired() {
        let backend = BootstrapBackend;
        assert_eq!(
            backend
                .search(json!({ "query": "abc" }))
                .await
                .expect("search"),
            json!({ "results": [] })
        );
        assert_eq!(
            backend.list_libraries(json!({})).await.expect("list"),
            json!({ "libraries": [] })
        );

        let read = backend
            .read(json!({ "doc_id": 1 }))
            .await
            .expect_err("read is not wired");
        assert!(matches!(read.kind, McpErrorKind::DocumentNotFound));
        assert!(read.detail.contains("No indexed document store"));
    }
}
