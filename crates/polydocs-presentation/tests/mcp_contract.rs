use polydocs_presentation::mcp::{
    contract::{
        MCP_PROTOCOL_VERSION, SEARCH_MAX_LIMIT, TOOL_LIST_LIBRARIES, TOOL_READ, TOOL_SEARCH,
        tool_definitions,
    },
    error::{McpErrorKind, map_error},
    format::render_chunk_content,
    server::{BootstrapBackend, InMemoryBackend, PolydocsMcpServer},
};
use serde_json::{Value, json};

#[test]
fn tools_list_exposes_only_retrieval_tools() {
    let tools = tool_definitions();
    let names = tools
        .iter()
        .map(|tool| tool["name"].as_str().expect("tool name"))
        .collect::<Vec<_>>();

    assert_eq!(MCP_PROTOCOL_VERSION, "2025-11-25");
    assert_eq!(names, [TOOL_SEARCH, TOOL_READ, TOOL_LIST_LIBRARIES]);
    assert!(!names.contains(&"add"));
}

#[test]
fn search_schema_limits_query_and_result_count() {
    let search = tool_definitions()
        .into_iter()
        .find(|tool| tool["name"] == TOOL_SEARCH)
        .expect("search tool");
    let schema = &search["inputSchema"];

    assert_eq!(schema["additionalProperties"], false);
    assert_eq!(schema["required"], json!(["query"]));
    assert_eq!(schema["properties"]["query"]["minLength"], 1);
    assert_eq!(schema["properties"]["query"]["maxLength"], 512);
    assert_eq!(schema["properties"]["limit"]["minimum"], 1);
    assert_eq!(schema["properties"]["limit"]["maximum"], SEARCH_MAX_LIMIT);
    assert_eq!(schema["properties"]["limit"]["default"], 10);
    assert_eq!(
        schema["properties"]["mode"]["enum"],
        json!(["keyword", "semantic", "hybrid"])
    );
}

#[test]
fn read_and_list_schemas_are_token_conscious() {
    let tools = tool_definitions();
    let read = tools
        .iter()
        .find(|tool| tool["name"] == TOOL_READ)
        .expect("read tool");
    let list = tools
        .iter()
        .find(|tool| tool["name"] == TOOL_LIST_LIBRARIES)
        .expect("list_libraries tool");

    assert_eq!(read["inputSchema"]["additionalProperties"], false);
    assert_eq!(
        read["inputSchema"]["oneOf"][0]["required"],
        json!(["doc_id"])
    );
    assert_eq!(
        read["inputSchema"]["oneOf"][1]["required"],
        json!(["library", "path"])
    );
    assert_eq!(
        read["inputSchema"]["properties"]["doc_id"]["type"],
        "integer"
    );
    assert_eq!(
        read["inputSchema"]["properties"]["chunk_index"]["minimum"],
        0
    );
    // max_bytes must not be present in the inputSchema
    assert!(
        read["inputSchema"]["properties"].get("max_bytes").is_none()
            || read["inputSchema"]["properties"]["max_bytes"].is_null(),
        "max_bytes must be removed from inputSchema"
    );
    assert_eq!(list["inputSchema"]["properties"], json!({}));
    assert_eq!(list["inputSchema"]["additionalProperties"], false);
    assert_eq!(
        list["outputSchema"]["properties"]["libraries"]["items"]["required"],
        json!(["name", "total_chunks", "commits_behind"])
    );
    // Findings #11/#19: list_libraries must advertise discovery metadata so an
    // agent can disambiguate libraries by description + keywords.
    let library_properties =
        &list["outputSchema"]["properties"]["libraries"]["items"]["properties"];
    assert_eq!(
        library_properties["description"]["type"],
        json!(["string", "null"]),
        "list_libraries must advertise a nullable description"
    );
    assert_eq!(
        library_properties["keywords"]["type"], "array",
        "list_libraries must advertise a keywords array"
    );
    assert_eq!(library_properties["keywords"]["items"]["type"], "string");
}

#[test]
fn search_output_schema_advertises_doc_id() {
    let search = tool_definitions()
        .into_iter()
        .find(|tool| tool["name"] == TOOL_SEARCH)
        .expect("search tool");
    let chunk_result = &search["outputSchema"]["properties"]["results"]["items"];

    let required = chunk_result["required"]
        .as_array()
        .expect("chunk_result required array");
    assert!(
        required.contains(&json!("doc_id")),
        "doc_id must be a required field of the search chunk_result schema"
    );
    assert_eq!(chunk_result["properties"]["doc_id"]["type"], "integer");
    assert_eq!(chunk_result["properties"]["doc_id"]["minimum"], 1);

    // Snippet-centric retrieval: the chunk_result schema advertises the
    // language and is_code fields (kept out of `required` for backward
    // compatibility) so an agent can prefer language-matched code snippets.
    assert_eq!(
        chunk_result["properties"]["is_code"]["type"], "boolean",
        "search chunk_result schema must advertise an is_code boolean"
    );
    assert_eq!(
        chunk_result["properties"]["language"]["type"],
        json!(["string", "null"]),
        "search chunk_result schema must advertise a nullable language"
    );
    assert!(
        !required.contains(&json!("is_code")) && !required.contains(&json!("language")),
        "language / is_code must stay optional for backward compatibility"
    );
}

#[test]
fn stale_chunks_render_warning_without_expanding_tool_count() {
    let rendered = render_chunk_content("2026-01-01", 147, "stale", "body");

    assert!(rendered.starts_with("[updated: 2026-01-01, 147 days ago, stale]"));
    assert!(rendered.contains("WARNING: this documentation chunk may be stale."));
    assert!(rendered.ends_with("body"));
}

#[test]
fn error_mapping_follows_use_case_sot_for_mcp_codes() {
    assert_eq!(map_error(McpErrorKind::ParseError).code, -32700);
    assert_eq!(map_error(McpErrorKind::MethodNotFound).code, -32601);
    assert_eq!(map_error(McpErrorKind::LibraryNotFound).code, 1001);
    assert_eq!(map_error(McpErrorKind::DocumentNotFound).code, 1002);
    assert_eq!(map_error(McpErrorKind::UntrustedOrigin).code, 1003);
    assert_eq!(map_error(McpErrorKind::AuthenticationFailed).code, 1004);
    assert_eq!(map_error(McpErrorKind::OfflineModeActive).code, 1005);
    assert_eq!(map_error(McpErrorKind::AlreadyExists).code, 1006);
    assert_eq!(map_error(McpErrorKind::InvalidParams).code, -32602);
    assert_eq!(map_error(McpErrorKind::StorageFailure).code, -32603);
    assert_eq!(
        map_error(McpErrorKind::AlreadyExists).polydocs_code,
        "ALREADY_EXISTS"
    );
}

#[tokio::test]
async fn server_handles_initialize_list_and_invalid_search_without_backend_work() {
    let server = PolydocsMcpServer::new(InMemoryBackend::default());

    let initialize = server
        .handle_json_rpc(json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-11-25",
                "capabilities": {},
                "clientInfo": { "name": "test", "version": "0" }
            }
        }))
        .await;
    assert_eq!(
        initialize["result"]["protocolVersion"],
        MCP_PROTOCOL_VERSION
    );

    let listed = server
        .handle_json_rpc(json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/list"
        }))
        .await;
    assert_eq!(listed["result"]["tools"].as_array().unwrap().len(), 3);

    let invalid = server
        .handle_json_rpc(json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "search",
                "arguments": { "query": "x", "limit": 21 }
            }
        }))
        .await;
    assert_eq!(invalid["error"]["code"], -32602);

    let invalid_library = server
        .handle_json_rpc(json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "tools/call",
            "params": {
                "name": "search",
                "arguments": { "query": "x", "library": 123 }
            }
        }))
        .await;
    assert_eq!(invalid_library["error"]["code"], -32602);

    let ambiguous_read = server
        .handle_json_rpc(json!({
            "jsonrpc": "2.0",
            "id": 6,
            "method": "tools/call",
            "params": {
                "name": "read",
                "arguments": { "doc_id": 1, "library": "nextjs", "path": "index.md" }
            }
        }))
        .await;
    assert_eq!(ambiguous_read["error"]["code"], -32602);

    let invalid_doc_identifier = server
        .handle_json_rpc(json!({
            "jsonrpc": "2.0",
            "id": 7,
            "method": "tools/call",
            "params": {
                "name": "read",
                "arguments": { "doc_id": 0 }
            }
        }))
        .await;
    assert_eq!(invalid_doc_identifier["error"]["code"], -32602);

    let empty_path = server
        .handle_json_rpc(json!({
            "jsonrpc": "2.0",
            "id": 8,
            "method": "tools/call",
            "params": {
                "name": "read",
                "arguments": { "library": "nextjs", "path": "" }
            }
        }))
        .await;
    assert_eq!(empty_path["error"]["code"], -32602);

    let unknown_method = server
        .handle_json_rpc(json!({
            "jsonrpc": "2.0",
            "id": 9,
            "method": "unknown/method"
        }))
        .await;
    assert_eq!(unknown_method["error"]["code"], -32601);
}

#[tokio::test]
async fn server_returns_tool_payload_as_single_json_text_content() {
    let backend = InMemoryBackend {
        search_response: json!({
            "results": [
                {
                    "library": "nextjs",
                    "path": "app/routing.md",
                    "chunk_index": 0,
                    "title": "Routing",
                    "url": "https://nextjs.org/docs/app/routing",
                    "content": "body",
                    "last_updated": "2026-03-15",
                    "age_days": 70,
                    "staleness_band": "recent",
                    "is_latest": true,
                    "commits_behind": 0,
                    "function_signatures": [],
                    "score": 0.9
                }
            ]
        }),
        ..Default::default()
    };
    let server = PolydocsMcpServer::new(backend);

    let response = server
        .handle_json_rpc(json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "search",
                "arguments": { "query": "routing", "limit": 1 }
            }
        }))
        .await;

    let text = response["result"]["content"][0]["text"]
        .as_str()
        .expect("text content");
    let payload: Value = serde_json::from_str(text).expect("JSON text content");
    assert_eq!(payload["results"][0]["library"], "nextjs");
    assert_eq!(response["result"]["content"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn max_bytes_argument_is_rejected_as_unknown() {
    let server = PolydocsMcpServer::new(InMemoryBackend::default());
    let response = server
        .handle_json_rpc(json!({
            "jsonrpc": "2.0",
            "id": 99,
            "method": "tools/call",
            "params": {
                "name": "read",
                "arguments": { "doc_id": 1, "max_bytes": 1024 }
            }
        }))
        .await;
    assert_eq!(
        response["error"]["code"], -32602,
        "max_bytes should be rejected as an unknown argument: {response}"
    );
}

#[test]
fn read_output_schema_chunk_count_minimum_is_1() {
    let tools = tool_definitions();
    let read = tools
        .iter()
        .find(|tool| tool["name"] == TOOL_READ)
        .expect("read tool");
    let chunk_count_minimum = &read["outputSchema"]["properties"]["chunk_count"]["minimum"];
    assert_eq!(
        chunk_count_minimum.as_u64(),
        Some(1),
        "chunk_count minimum should be 1, got: {chunk_count_minimum}"
    );
}

#[tokio::test]
async fn bootstrap_backend_does_not_turn_unindexed_search_into_storage_failure() {
    let server = PolydocsMcpServer::new(BootstrapBackend);

    let search = server
        .handle_json_rpc(json!({
            "jsonrpc": "2.0",
            "id": 10,
            "method": "tools/call",
            "params": {
                "name": "search",
                "arguments": { "query": "routing" }
            }
        }))
        .await;
    let search_text = search["result"]["content"][0]["text"]
        .as_str()
        .expect("search text");
    assert_eq!(
        serde_json::from_str::<Value>(search_text).unwrap(),
        json!({ "results": [] })
    );

    let read = server
        .handle_json_rpc(json!({
            "jsonrpc": "2.0",
            "id": 11,
            "method": "tools/call",
            "params": {
                "name": "read",
                "arguments": { "doc_id": 1 }
            }
        }))
        .await;
    assert_eq!(read["error"]["code"], 1002);
    assert_eq!(read["error"]["data"]["polydocs_code"], "RESOURCE_NOT_FOUND");
}
