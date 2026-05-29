#[tokio::main]
async fn main() {
    if let Err(error) = polydocs_presentation::mcp::run_stdio().await {
        eprintln!("polydocs MCP server failed: {error}");
        std::process::exit(1);
    }
}
