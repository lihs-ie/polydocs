use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum McpErrorKind {
    ParseError,
    MethodNotFound,
    LibraryNotFound,
    DocumentNotFound,
    UntrustedOrigin,
    AuthenticationFailed,
    AlreadyExists,
    OfflineModeActive,
    EmbeddingUnavailable,
    InvalidParams,
    StorageFailure,
    Internal,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct McpError {
    pub code: i32,
    pub polydocs_code: &'static str,
    pub message: &'static str,
}

pub fn map_error(kind: McpErrorKind) -> McpError {
    match kind {
        McpErrorKind::ParseError => McpError {
            code: -32700,
            polydocs_code: "PARSE_ERROR",
            message: "Parse error",
        },
        McpErrorKind::MethodNotFound => McpError {
            code: -32601,
            polydocs_code: "METHOD_NOT_FOUND",
            message: "Method not found",
        },
        McpErrorKind::LibraryNotFound => McpError {
            code: 1001,
            polydocs_code: "RESOURCE_NOT_FOUND",
            message: "Library not found",
        },
        McpErrorKind::DocumentNotFound => McpError {
            code: 1002,
            polydocs_code: "RESOURCE_NOT_FOUND",
            message: "Document not found",
        },
        McpErrorKind::UntrustedOrigin => McpError {
            code: 1003,
            polydocs_code: "PERMISSION_DENIED",
            message: "Permission denied",
        },
        McpErrorKind::AuthenticationFailed => McpError {
            code: 1004,
            polydocs_code: "EXTERNAL_ERROR",
            message: "Authentication failed",
        },
        McpErrorKind::AlreadyExists => McpError {
            code: 1006,
            polydocs_code: "ALREADY_EXISTS",
            message: "Already exists",
        },
        McpErrorKind::OfflineModeActive => McpError {
            code: 1005,
            polydocs_code: "OFFLINE_MODE",
            message: "Offline mode active",
        },
        McpErrorKind::EmbeddingUnavailable => McpError {
            code: 0,
            polydocs_code: "DEGRADED",
            message: "DEGRADED: embedding unavailable; search continues in FTS5-only mode",
        },
        McpErrorKind::InvalidParams => McpError {
            code: -32602,
            polydocs_code: "INVALID_PARAMS",
            message: "Invalid params",
        },
        McpErrorKind::StorageFailure | McpErrorKind::Internal => McpError {
            code: -32603,
            polydocs_code: "INTERNAL_ERROR",
            message: "Internal error: storage failure",
        },
    }
}

pub fn error_value(id: Value, kind: McpErrorKind, detail: impl Into<String>) -> Value {
    let mapped = map_error(kind);
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": mapped.code,
            "message": mapped.message,
            "data": {
                "polydocs_code": mapped.polydocs_code,
                "detail": detail.into()
            }
        }
    })
}
