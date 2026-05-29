use serde_json::{Value, json};

pub const MCP_PROTOCOL_VERSION: &str = "2025-11-25";
pub const SEARCH_MAX_LIMIT: u8 = 20;
pub const SEARCH_DEFAULT_LIMIT: u8 = 10;
pub const QUERY_MAX_LENGTH: u16 = 512;
pub const READ_MAX_BYTES: usize = 64 * 1024;

pub const TOOL_SEARCH: &str = "search";
pub const TOOL_READ: &str = "read";
pub const TOOL_LIST_LIBRARIES: &str = "list_libraries";

pub fn tool_definitions() -> Vec<Value> {
    vec![search_tool(), read_tool(), list_libraries_tool()]
}

fn search_tool() -> Value {
    json!({
        "name": TOOL_SEARCH,
        "description": "Search indexed documentation chunks with bounded retrieval output.",
        "inputSchema": {
            "type": "object",
            "required": ["query"],
            "additionalProperties": false,
            "properties": {
                "query": {
                    "type": "string",
                    "minLength": 1,
                    "maxLength": QUERY_MAX_LENGTH,
                    "description": "Natural language query for indexed documentation."
                },
                "library": {
                    "type": "string",
                    "description": "Optional library name filter."
                },
                "limit": {
                    "type": "integer",
                    "minimum": 1,
                    "maximum": SEARCH_MAX_LIMIT,
                    "default": SEARCH_DEFAULT_LIMIT,
                    "description": "Maximum number of returned chunks."
                },
                "mode": {
                    "type": "string",
                    "enum": ["keyword", "semantic", "hybrid"],
                    "default": "hybrid"
                }
            }
        },
        "outputSchema": search_output_schema()
    })
}

fn read_tool() -> Value {
    json!({
        "name": TOOL_READ,
        "description": "Read one indexed document or one document chunk with citation metadata.",
        "inputSchema": {
            "type": "object",
            "additionalProperties": false,
            "oneOf": [
                { "required": ["doc_id"] },
                { "required": ["library", "path"] }
            ],
            "properties": {
                "doc_id": {
                    "type": "integer",
                    "minimum": 1,
                    "description": "External API document identifier."
                },
                "library": {
                    "type": "string",
                    "minLength": 1
                },
                "path": {
                    "type": "string",
                    "minLength": 1
                },
                "chunk_index": {
                    "type": "integer",
                    "minimum": 0,
                    "description": "Optional chunk index. Prefer this for token-bounded reads."
                },
                "max_bytes": {
                    "type": "integer",
                    "minimum": 1,
                    "maximum": READ_MAX_BYTES,
                    "default": READ_MAX_BYTES,
                    "description": "Safety cap for full-document reads."
                }
            }
        },
        "outputSchema": read_output_schema()
    })
}

fn list_libraries_tool() -> Value {
    json!({
        "name": TOOL_LIST_LIBRARIES,
        "description": "List indexed libraries with freshness summaries only.",
        "inputSchema": {
            "type": "object",
            "properties": {},
            "additionalProperties": false
        },
        "outputSchema": list_libraries_output_schema()
    })
}

fn search_output_schema() -> Value {
    json!({
        "type": "object",
        "required": ["results"],
        "properties": {
            "results": {
                "type": "array",
                "items": chunk_result_schema()
            }
        }
    })
}

fn read_output_schema() -> Value {
    json!({
        "type": "object",
        "required": [
            "library", "path", "title", "content", "url", "last_updated",
            "age_days", "staleness_band", "is_latest", "commits_behind", "chunk_count"
        ],
        "properties": {
            "library": { "type": "string" },
            "path": { "type": "string" },
            "title": { "type": "string" },
            "content": { "type": "string" },
            "url": { "type": "string", "format": "uri" },
            "last_updated": { "type": "string" },
            "age_days": { "type": "integer", "minimum": 0 },
            "staleness_band": staleness_band_schema(),
            "is_latest": { "type": "boolean" },
            "commits_behind": { "type": "integer", "minimum": 0 },
            "chunk_count": { "type": "integer", "minimum": 0 },
            "chunk_index": { "type": "integer", "minimum": 0 },
            "function_signatures": {
                "type": "array",
                "items": { "type": "string" }
            }
        }
    })
}

fn list_libraries_output_schema() -> Value {
    json!({
        "type": "object",
        "required": ["libraries"],
        "properties": {
            "libraries": {
                "type": "array",
                "items": {
                    "type": "object",
                    "required": [
                        "name", "total_chunks", "commits_behind"
                    ],
                    "properties": {
                        "name": { "type": "string" },
                        "version": { "type": ["string", "null"] },
                        "last_indexed": { "type": ["string", "null"] },
                        "total_chunks": { "type": "integer", "minimum": 0 },
                        "oldest_age_days": { "type": ["integer", "null"], "minimum": 0 },
                        "commits_behind": { "type": "integer", "minimum": 0 },
                        "staleness_band": staleness_band_schema()
                    }
                }
            }
        }
    })
}

fn chunk_result_schema() -> Value {
    json!({
        "type": "object",
        "required": [
            "library", "path", "chunk_index", "title", "url", "content",
            "last_updated", "age_days", "staleness_band", "is_latest",
            "commits_behind", "score"
        ],
        "properties": {
            "library": { "type": "string" },
            "path": { "type": "string" },
            "chunk_index": { "type": "integer", "minimum": 0 },
            "title": { "type": "string" },
            "url": { "type": "string", "format": "uri" },
            "content": { "type": "string" },
            "last_updated": { "type": "string" },
            "age_days": { "type": "integer", "minimum": 0 },
            "staleness_band": staleness_band_schema(),
            "is_latest": { "type": "boolean" },
            "commits_behind": { "type": "integer", "minimum": 0 },
            "function_signatures": {
                "type": "array",
                "items": { "type": "string" }
            },
            "score": { "type": "number" }
        }
    })
}

fn staleness_band_schema() -> Value {
    json!({
        "type": "string",
        "enum": ["fresh", "recent", "stale", "outdated"]
    })
}

pub fn validate_tool_arguments(name: &str, arguments: &Value) -> Result<(), String> {
    match name {
        TOOL_SEARCH => validate_search_arguments(arguments),
        TOOL_READ => validate_read_arguments(arguments),
        TOOL_LIST_LIBRARIES => validate_empty_arguments(arguments),
        _ => Err(format!("unknown tool: {name}")),
    }
}

fn validate_search_arguments(arguments: &Value) -> Result<(), String> {
    let object = arguments
        .as_object()
        .ok_or_else(|| "arguments must be an object".to_string())?;
    reject_unknown_keys(
        object.keys().map(String::as_str),
        &["query", "library", "limit", "mode"],
    )?;

    let query = object
        .get("query")
        .and_then(Value::as_str)
        .ok_or_else(|| "query is required".to_string())?;
    if query.is_empty() {
        return Err("query must not be empty".to_string());
    }
    if query.chars().count() > usize::from(QUERY_MAX_LENGTH) {
        return Err(format!(
            "query must be at most {QUERY_MAX_LENGTH} characters"
        ));
    }

    if let Some(limit) = object.get("limit").and_then(Value::as_i64) {
        if !(1..=i64::from(SEARCH_MAX_LIMIT)).contains(&limit) {
            return Err(format!("limit must be between 1 and {SEARCH_MAX_LIMIT}"));
        }
    }
    if object.get("limit").is_some_and(|value| !value.is_i64()) {
        return Err("limit must be an integer".to_string());
    }

    if object
        .get("library")
        .is_some_and(|value| !value.is_string())
    {
        return Err("library must be a string".to_string());
    }

    if let Some(mode) = object.get("mode").and_then(Value::as_str) {
        if !matches!(mode, "keyword" | "semantic" | "hybrid") {
            return Err("mode must be keyword, semantic, or hybrid".to_string());
        }
    }
    if object.get("mode").is_some_and(|value| !value.is_string()) {
        return Err("mode must be a string".to_string());
    }

    Ok(())
}

fn validate_read_arguments(arguments: &Value) -> Result<(), String> {
    let object = arguments
        .as_object()
        .ok_or_else(|| "arguments must be an object".to_string())?;
    reject_unknown_keys(
        object.keys().map(String::as_str),
        &["doc_id", "library", "path", "chunk_index", "max_bytes"],
    )?;

    let has_doc_selector = object.contains_key("doc_id");
    if let Some(identifier) = object.get("doc_id").and_then(Value::as_i64) {
        if identifier < 1 {
            return Err("doc_id must be at least 1".to_string());
        }
    } else if has_doc_selector {
        return Err("doc_id must be an integer".to_string());
    }

    let library = object.get("library");
    let path = object.get("path");
    let has_library_path_selector = library.is_some() || path.is_some();
    if let Some(library) = library {
        let library = library
            .as_str()
            .ok_or_else(|| "library must be a string".to_string())?;
        if library.is_empty() {
            return Err("library must not be empty".to_string());
        }
    }
    if let Some(path) = path {
        let path = path
            .as_str()
            .ok_or_else(|| "path must be a string".to_string())?;
        if path.is_empty() {
            return Err("path must not be empty".to_string());
        }
    }

    let has_complete_library_path = library.is_some() && path.is_some();
    if has_doc_selector == has_complete_library_path
        || has_library_path_selector != has_complete_library_path
    {
        return Err("read requires doc_id or library + path".to_string());
    }

    if let Some(index) = object.get("chunk_index").and_then(Value::as_i64) {
        if index < 0 {
            return Err("chunk_index must be non-negative".to_string());
        }
    }
    if object
        .get("chunk_index")
        .is_some_and(|value| !value.is_i64())
    {
        return Err("chunk_index must be an integer".to_string());
    }

    if let Some(max_bytes) = object.get("max_bytes").and_then(Value::as_u64) {
        if max_bytes == 0 || max_bytes > READ_MAX_BYTES as u64 {
            return Err(format!("max_bytes must be between 1 and {READ_MAX_BYTES}"));
        }
    }
    if object.get("max_bytes").is_some_and(|value| !value.is_u64()) {
        return Err("max_bytes must be an integer".to_string());
    }

    Ok(())
}

fn validate_empty_arguments(arguments: &Value) -> Result<(), String> {
    if arguments.as_object().is_some_and(serde_json::Map::is_empty) {
        Ok(())
    } else {
        Err("list_libraries does not accept arguments".to_string())
    }
}

fn reject_unknown_keys<'a>(
    keys: impl Iterator<Item = &'a str>,
    allowed: &[&str],
) -> Result<(), String> {
    for key in keys {
        if !allowed.contains(&key) {
            return Err(format!("unknown argument: {key}"));
        }
    }
    Ok(())
}
