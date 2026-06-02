// REQ-NF-004: MCP server must sustain >= 600 req/min (10 req/s) for the `search` tool.
//
// Strategy: send 600 concurrent JSON-RPC search requests against an in-process
// `PolydocsMcpServer<InMemoryBackend>` (no I/O, pure in-memory) and assert that
// all 600 complete within 60 seconds.  Using an in-memory backend isolates the
// JSON-RPC dispatch path — the throughput target is conservative enough that any
// realistic backend will also clear it once real SQLite + WAL concurrent reads are
// wired in.
//
// CI placement: runs unconditionally on every push/PR (cargo test --all) because
// the 60 s budget is generous and the in-memory backend is fast.  Nightly cron
// additionally runs `cargo bench` for criterion latency regression tracking.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use polydocs_presentation::mcp::server::{InMemoryBackend, PolydocsMcpServer};
use serde_json::json;

/// Number of requests that must complete within the time budget.
/// 600 req/min == 10 req/s, so 600 requests must finish in 60 seconds.
const TARGET_REQUESTS: usize = 600;

/// Wall-clock budget for all `TARGET_REQUESTS` to complete.
const BUDGET: Duration = Duration::from_secs(60);

/// Concurrency: how many tasks run in parallel.
const CONCURRENCY: usize = 10;

/// Build a shared server backed by a fast in-memory backend.
fn build_server() -> Arc<PolydocsMcpServer<InMemoryBackend>> {
    let backend = InMemoryBackend {
        search_response: json!({
            "results": [
                {
                    "library": "nextjs",
                    "path": "app/routing.md",
                    "chunk_index": 0,
                    "title": "Routing",
                    "url": "https://nextjs.org/docs/app/routing",
                    "content": "Next.js App Router routing overview.",
                    "last_updated": "2026-03-15",
                    "age_days": 79,
                    "staleness_band": "recent",
                    "is_latest": true,
                    "commits_behind": 0,
                    "function_signatures": [],
                    "score": 0.95
                }
            ]
        }),
        ..Default::default()
    };
    Arc::new(PolydocsMcpServer::new(backend))
}

/// Verify that `TARGET_REQUESTS` search calls complete within `BUDGET`.
///
/// Requests are fanned out across `CONCURRENCY` concurrent tokio tasks so the
/// scheduler has room to pipeline work without creating `TARGET_REQUESTS`
/// separate tasks (which would slow test teardown).
#[tokio::test(flavor = "multi_thread")]
async fn search_tool_sustains_600_requests_per_minute() {
    let server = build_server();
    let started = Instant::now();

    // Divide requests across concurrent worker tasks.
    let requests_per_worker = TARGET_REQUESTS / CONCURRENCY;
    let mut join_handles = Vec::with_capacity(CONCURRENCY);

    for worker_index in 0..CONCURRENCY {
        let server_clone = Arc::clone(&server);
        let handle = tokio::spawn(async move {
            for request_index in 0..requests_per_worker {
                let unique_id = (worker_index * requests_per_worker + request_index) as u64 + 1;
                let response = server_clone
                    .handle_json_rpc(json!({
                        "jsonrpc": "2.0",
                        "id": unique_id,
                        "method": "tools/call",
                        "params": {
                            "name": "search",
                            "arguments": {
                                "query": "Next.js routing",
                                "limit": 5,
                                "mode": "keyword"
                            }
                        }
                    }))
                    .await;

                // Every response must be a successful JSON-RPC result, not an error.
                assert!(
                    response.get("result").is_some(),
                    "worker {worker_index} request {request_index}: expected result, got error: {response}"
                );
            }
        });
        join_handles.push(handle);
    }

    // Wait for all workers to finish.
    for handle in join_handles {
        handle.await.expect("worker task panicked");
    }

    let elapsed = started.elapsed();

    assert!(
        elapsed <= BUDGET,
        "Throughput test failed: {TARGET_REQUESTS} requests took {elapsed:.2?}, exceeding the {BUDGET:.0?} budget (REQ-NF-004: >= 600 req/min)"
    );

    // Informational: log actual throughput so CI logs are readable.
    let throughput = TARGET_REQUESTS as f64 / elapsed.as_secs_f64() * 60.0;
    println!(
        "MCP throughput: {TARGET_REQUESTS} requests in {elapsed:.2?} = {throughput:.0} req/min (target: 600 req/min)"
    );
}

/// Smoke-test that a single search round-trip returns a valid MCP response.
/// This guards against regressions that would make the throughput test vacuously
/// pass (e.g. early returns on malformed requests).
#[tokio::test]
async fn single_search_returns_non_empty_result_content() {
    let server = build_server();

    let response = server
        .handle_json_rpc(json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": "search",
                "arguments": { "query": "routing" }
            }
        }))
        .await;

    let content = response["result"]["content"]
        .as_array()
        .expect("content array");
    assert!(
        !content.is_empty(),
        "search must return at least one content item"
    );

    let text = content[0]["text"].as_str().expect("text field");
    let payload: serde_json::Value = serde_json::from_str(text).expect("valid JSON in text field");
    let results = payload["results"].as_array().expect("results array");
    assert!(
        !results.is_empty(),
        "search response must contain at least one result"
    );
    assert_eq!(results[0]["library"], "nextjs");
}
