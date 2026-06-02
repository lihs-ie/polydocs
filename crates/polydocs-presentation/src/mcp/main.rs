use polydocs_presentation::{composition::Infrastructure, logging, mcp::run_stdio_with_backend};

#[tokio::main]
async fn main() {
    logging::init_logging();

    let infra = match Infrastructure::build(None) {
        Ok(infra) => infra,
        Err(error) => {
            eprintln!("polydocs MCP server startup failed: {error}");
            std::process::exit(1);
        }
    };

    let backend = infra.build_mcp_backend().await;

    if let Err(error) = run_stdio_with_backend(backend).await {
        eprintln!("polydocs MCP server failed: {error}");
        std::process::exit(1);
    }
}
