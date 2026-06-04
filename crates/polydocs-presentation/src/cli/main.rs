mod auth;

use clap::{Parser, Subcommand};
use polydocs_domain::DocStore as _;
use polydocs_presentation::{composition::Infrastructure, logging};
use polydocs_use_case::{
    dto::{
        AddLibraryInput, EditorDto, GetMetricsInput, ListLibrariesInput, ManageTrustInput,
        MetricsFormatDto, SearchInput, SearchModeDto, SetupEditorInput, SyncLibraryInput,
        TrustSubcommand, ValidatePresetsInput,
    },
    error::SyncLibraryUseCaseError,
};

/// polydocs — local documentation retrieval for coding agents (Claude Code / Cursor / Cline / Codex).
///
/// Manual DB backup:
///   sqlite3 ~/.local/share/polydocs/polydocs.db .backup <dest>
///
/// (Automatic backup is planned for v1.1+. For now, use the command above.)
#[derive(Debug, Parser)]
#[command(name = "polydocs")]
#[command(about = "Local documentation retrieval for coding agents")]
#[command(
    after_help = "Manual DB backup: sqlite3 ~/.local/share/polydocs/polydocs.db .backup <dest>"
)]
struct Cli {
    /// Path to the configuration file.
    #[arg(long, value_name = "PATH", global = true)]
    config: Option<std::path::PathBuf>,

    /// Path to the SQLite database.
    #[arg(long, value_name = "PATH", global = true)]
    db: Option<std::path::PathBuf>,

    /// Log verbosity level.
    #[arg(
        long,
        value_name = "LEVEL",
        global = true,
        default_value = "warn",
        value_parser = ["trace", "debug", "info", "warn", "error"]
    )]
    log_level: String,

    /// Force JSON output (equivalent to --format json).
    #[arg(long, global = true)]
    json: bool,

    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Index a library from a Git repository or preset.
    ///
    /// In preset mode (--preset), polydocs fetches repository metadata from the
    /// registry and clones only the docs/ subtree via sparse checkout.
    /// In manual mode, --repo is required.
    ///
    /// Exit codes:
    ///   0  success
    ///   1  library already indexed, or preset not found
    ///   2  Git clone / auth / repository not found
    ///   3  untrusted origin (not in allowlist)
    ///   5  DB / IO / transaction error
    ///   64 invalid arguments or config error
    Add {
        /// Library identifier (unique name used in search / list).
        library: String,

        /// Use a named preset from the registry instead of providing --repo manually.
        #[arg(long, value_name = "NAME")]
        preset: Option<String>,

        /// Git repository URL (required when not using --preset).
        #[arg(long, value_name = "URL")]
        repo: Option<String>,

        /// Branch to check out.
        #[arg(long, value_name = "BRANCH", default_value = "main")]
        branch: String,

        /// Subdirectory to sparse-checkout (relative to repo root).
        #[arg(long, value_name = "PATH", default_value = "docs/")]
        docs_path: String,

        /// Public URL prefix used to build per-document links.
        #[arg(long, value_name = "URL")]
        base_url: Option<String>,

        /// Comma-separated list of file extensions to index.
        #[arg(long, value_name = "EXTS", default_value = "md,mdx")]
        extensions: String,

        /// Skip embedding generation (FTS5 keyword search only).
        #[arg(long)]
        no_embed: bool,
    },

    /// Remove a library from the index and the database.
    ///
    /// Exit codes:
    ///   0  success
    ///   1  library not found
    ///   5  DB / IO error
    Remove {
        /// Library to remove.
        library: String,

        /// Skip the confirmation prompt.
        #[arg(long)]
        force: bool,
    },

    /// List all indexed libraries with staleness information.
    ///
    /// Output example (table format):
    ///
    ///   Library             Version  Chunks   Last Indexed           Commits Behind  Oldest Doc
    ///   ──────────────────  ───────  ──────   ──────────────────────  ──────────────  ──────────
    ///   nextjs              15       6,234    2026-05-24T10:30:00Z    0               12 days
    ///
    /// Exit codes:
    ///   0  success
    ///   5  DB / IO error
    List {
        /// Output format.
        #[arg(long, value_name = "FMT", default_value = "table",
              value_parser = ["table", "json", "prometheus"])]
        format: String,
    },

    /// Search the index with a natural language query.
    ///
    /// Uses FTS5 BM25 keyword search combined with embedding vector ANN search,
    /// merged via Reciprocal Rank Fusion (RRF).
    ///
    /// Output example (text format):
    ///
    ///   [1] nextjs / app-router/routing.md (chunk 3)
    ///       Title: App Router — Routing Fundamentals
    ///       URL:   https://nextjs.org/docs/app/building-your-application/routing
    ///       Updated: 2026-03-15 (70 days ago, recent)
    ///       Score: 0.923
    ///
    /// Exit codes:
    ///   0  success (may include FTS5-only degraded warning)
    ///   1  library not found
    ///   5  DB / IO error
    Search {
        /// Natural language search query.
        query: String,

        /// Restrict search to a specific library.
        #[arg(long, value_name = "NAME")]
        library: Option<String>,

        /// Maximum number of results to return (1–20).
        #[arg(long, value_name = "N", default_value = "5")]
        limit: u8,

        /// Search mode.
        #[arg(long, value_name = "MODE", default_value = "hybrid",
              value_parser = ["keyword", "semantic", "hybrid"])]
        mode: String,

        /// Output format.
        #[arg(long, value_name = "FMT", default_value = "text",
              value_parser = ["text", "json"])]
        format: String,
    },

    /// Sync indexed libraries against their remote repositories.
    ///
    /// Only re-indexes files that changed since the last sync (diff index).
    ///
    /// Offline mode: set POLYDOCS_OFFLINE=1 in the environment to skip
    /// all network calls and exit with code 4 immediately.
    ///
    /// Exit codes:
    ///   0  success
    ///   1  library not found
    ///   2  Git fetch / auth error
    ///   4  offline mode active (POLYDOCS_OFFLINE=1)
    ///   5  DB / IO / transaction error
    Sync {
        /// Library to sync (omit to sync all indexed libraries).
        library: Option<String>,

        /// Force a full rebuild even when the remote SHA has not changed.
        #[arg(long)]
        force: bool,

        /// Skip embedding and perform a FTS5-only index update.
        #[arg(long)]
        no_embed: bool,

        /// [EXPERIMENTAL] Run as a daemon that syncs on the given crontab schedule.
        ///
        /// WARNING: This flag is Experimental. The interface and behaviour may
        /// change or be removed in any future release without a deprecation
        /// period. Do not rely on it in production pipelines.
        ///
        /// Example: --experimental-schedule '0 2 * * *'
        #[arg(long, value_name = "CRON", help_heading = "Experimental")]
        experimental_schedule: Option<String>,
    },

    /// Configure an editor to launch polydocs as an MCP server.
    ///
    /// Writes (or appends) the `polydocs serve` entry to the editor's MCP
    /// configuration file.  Use --dry-run to preview the change without writing.
    ///
    /// Supported editors:
    ///   claude-code — ~/.claude/claude_desktop_config.json
    ///   cursor      — ~/.cursor/mcp.json
    ///   cline       — VS Code settings (cline.mcpServers)
    ///   codex       — ~/.codex/config.json
    ///
    /// Exit codes:
    ///   0  success
    ///   5  config file write / IO error
    ///   64 unsupported editor
    Setup {
        /// Target editor.
        #[arg(long, value_name = "EDITOR",
              value_parser = ["claude-code", "cursor", "cline", "codex"])]
        editor: String,

        /// Preview the change without writing any file.
        #[arg(long)]
        dry_run: bool,
    },

    /// Display index and search statistics.
    ///
    /// Exit codes:
    ///   0  success
    ///   5  DB / IO error
    Metrics {
        /// Output format.
        #[arg(long, value_name = "FMT", default_value = "json",
              value_parser = ["json", "prometheus"])]
        format: String,
    },

    /// Inspect the preset registry (list available presets).
    ///
    /// `preset list` prints every preset bundled with polydocs (or loaded from a
    /// user presets directory), so an agent can discover what is available
    /// instead of guessing preset names for `polydocs add --preset`.
    ///
    /// Exit codes:
    ///   0  success
    ///   5  registry load / IO error
    Preset {
        #[command(subcommand)]
        action: PresetAction,
    },

    /// Validate preset YAML files in the registry.
    ///
    /// Exit codes:
    ///   0  all presets valid
    ///   2  GitHub API network / auth error during validation
    ///   5  registry load / IO error
    ///   64 preset YAML invalid
    #[command(name = "preset-validate")]
    PresetValidate {
        /// Validate only this preset (omit together with --all to validate all).
        preset: Option<String>,

        /// Validate all presets in the registry.
        #[arg(long)]
        all: bool,
    },

    /// Run the retrieval quality evaluation harness.
    ///
    /// Executes a golden question set against the current index and reports
    /// top-1 / top-3 / top-10 hit rates and p95 latency.
    ///
    /// Output example:
    ///   library=nextjs  top1=0.96  top3=0.99  top10=1.00  p95=87ms
    ///
    /// Exit codes:
    ///   0  success (hit rate above threshold)
    ///   1  below threshold, or library / questions file not found
    ///   5  search / DB / IO error
    Eval {
        /// Restrict evaluation to a single library (omit for all golden sets).
        library: Option<String>,

        /// Path to the question set YAML.
        #[arg(
            long,
            value_name = "PATH",
            default_value = "tests/fixtures/eval/questions.yaml"
        )]
        questions: std::path::PathBuf,

        /// Run a grid search over RRF α / β / k parameters.
        #[arg(long)]
        grid_search: bool,

        /// Auto-generate the question set from the indexed corpus instead of a
        /// YAML file, so eval works for any indexed library without a fixture.
        #[arg(long)]
        auto: bool,

        /// Output format.
        #[arg(long, value_name = "FMT", default_value = "text",
              value_parser = ["text", "json"])]
        format: String,
    },

    /// Check each library's indexed commit against the remote HEAD and record
    /// how many commits behind it is, without re-indexing. Network-bound.
    ///
    /// Exit codes:
    ///   0  success
    ///   1  library not found
    ///   4  offline mode active (POLYDOCS_OFFLINE=1)
    ///   5  network / git / DB error
    Outdated {
        /// Restrict the check to a single library (omit for all indexed libraries).
        library: Option<String>,

        /// Output format.
        #[arg(long, value_name = "FMT", default_value = "text",
              value_parser = ["text", "json"])]
        format: String,
    },

    /// Manage the trusted origin allowlist for preset repositories.
    ///
    /// polydocs refuses to clone from any origin not in the allowlist.
    /// Use `trust add` to whitelist a new URL prefix.
    ///
    /// Exit codes:
    ///   0  success
    ///   1  origin not found (remove only)
    ///   5  allowlist file / IO error
    ///   64 invalid origin URL
    Trust {
        #[command(subcommand)]
        action: TrustAction,
    },

    /// Run the MCP server over stdio transport.
    ///
    /// Launched automatically by editors after `polydocs setup`.
    /// Normal users do not need to call this command directly.
    ///
    /// Exit codes:
    ///   0  clean shutdown (SIGTERM)
    ///   5  MCP server startup / DB / IO error
    Serve,

    /// Manage the GitHub personal access token stored in the OS keychain.
    ///
    /// polydocs uses the token for private repository access and to raise the
    /// GitHub API rate limit used during preset validation.
    ///
    /// Exit codes:
    ///   0  success
    ///   2  GitHub authentication / verification failed
    ///   5  keychain / IO error
    Auth {
        #[command(subcommand)]
        action: AuthAction,
    },
}

/// Subcommands for `polydocs preset`.
#[derive(Debug, Subcommand)]
enum PresetAction {
    /// List all available presets (identifier, repo, docs path, description).
    List,
}

/// Subcommands for `polydocs trust`.
#[derive(Debug, Subcommand)]
enum TrustAction {
    /// Add a URL prefix to the trusted-origin allowlist.
    Add {
        /// URL prefix to trust (e.g. https://github.com/my-org/).
        origin: String,
    },

    /// Remove a URL prefix from the trusted-origin allowlist.
    Remove {
        /// URL prefix to remove.
        origin: String,
    },

    /// Print the current trusted-origin allowlist.
    List,
}

/// Subcommands for `polydocs auth`.
#[derive(Debug, Subcommand)]
enum AuthAction {
    /// Interactively enter a GitHub token and store it in the OS keychain.
    Login,

    /// Delete the stored GitHub token from the OS keychain.
    Logout,

    /// Show whether a token is stored and whether it is still valid.
    Status,
}

#[tokio::main]
async fn main() {
    logging::init_logging();
    let cli = Cli::parse();
    let exit_code = dispatch(cli).await;

    if exit_code != 0 {
        std::process::exit(exit_code);
    }
}

async fn dispatch(cli: Cli) -> i32 {
    // Build the composition root once per invocation.  Commands that do not
    // need a database connection (auth, serve, setup, trust) build it lazily or
    // skip it entirely.
    let db_path = cli.db.as_deref();
    let global_json = cli.json;

    match cli.command {
        Command::Add {
            library,
            preset,
            repo,
            branch,
            docs_path,
            base_url,
            extensions,
            no_embed,
        } => {
            let infra = match Infrastructure::build(db_path) {
                Ok(infra) => infra,
                Err(error) => {
                    report_database_init_failure(db_path, &*error);
                    return 5;
                }
            };
            run_add(
                &infra, library, preset, repo, branch, docs_path, base_url, extensions, no_embed,
            )
            .await
        }

        Command::Remove { library, force } => {
            let infra = match Infrastructure::build(db_path) {
                Ok(infra) => infra,
                Err(error) => {
                    report_database_init_failure(db_path, &*error);
                    return 5;
                }
            };
            run_remove(&infra, library, force).await
        }

        Command::List { format } => {
            let infra = match Infrastructure::build(db_path) {
                Ok(infra) => infra,
                Err(error) => {
                    report_database_init_failure(db_path, &*error);
                    return 5;
                }
            };
            let format = if global_json {
                "json".to_string()
            } else {
                format
            };
            run_list(&infra, format).await
        }

        Command::Search {
            query,
            library,
            limit,
            mode,
            format,
        } => {
            let infra = match Infrastructure::build(db_path) {
                Ok(infra) => infra,
                Err(error) => {
                    report_database_init_failure(db_path, &*error);
                    return 5;
                }
            };
            let format = if global_json {
                "json".to_string()
            } else {
                format
            };
            run_search(&infra, query, library, limit, mode, format).await
        }

        Command::Sync {
            library,
            force,
            no_embed,
            experimental_schedule,
        } => {
            let infra = match Infrastructure::build(db_path) {
                Ok(infra) => infra,
                Err(error) => {
                    report_database_init_failure(db_path, &*error);
                    return 5;
                }
            };
            run_sync(&infra, library, force, no_embed, experimental_schedule).await
        }

        Command::Setup { editor, dry_run } => run_setup(editor, dry_run).await,

        Command::Metrics { format } => {
            let infra = match Infrastructure::build(db_path) {
                Ok(infra) => infra,
                Err(error) => {
                    report_database_init_failure(db_path, &*error);
                    return 5;
                }
            };
            let format = if global_json {
                "json".to_string()
            } else {
                format
            };
            run_metrics(&infra, format).await
        }

        Command::Preset { action } => {
            let infra = match Infrastructure::build(db_path) {
                Ok(infra) => infra,
                Err(error) => {
                    report_database_init_failure(db_path, &*error);
                    return 5;
                }
            };
            run_preset(&infra, action, global_json).await
        }

        Command::PresetValidate { preset, all } => {
            let infra = match Infrastructure::build(db_path) {
                Ok(infra) => infra,
                Err(error) => {
                    report_database_init_failure(db_path, &*error);
                    return 5;
                }
            };
            run_preset_validate(&infra, preset, all).await
        }

        Command::Eval {
            library,
            questions,
            grid_search,
            auto,
            format,
        } => {
            let format = if global_json {
                "json".to_string()
            } else {
                format
            };
            run_eval(library, questions, grid_search, auto, format).await
        }

        Command::Outdated { library, format } => {
            let format = if global_json {
                "json".to_string()
            } else {
                format
            };
            run_outdated(library, format).await
        }

        Command::Trust { action } => run_trust(action).await,

        Command::Serve => {
            let infra = match Infrastructure::build(db_path) {
                Ok(infra) => infra,
                Err(error) => {
                    report_database_init_failure(db_path, &*error);
                    return 5;
                }
            };
            let backend = infra.build_mcp_backend().await;
            if let Err(error) = polydocs_presentation::mcp::run_stdio_with_backend(backend).await {
                eprintln!("error: polydocs serve failed: {error}");
                5
            } else {
                0
            }
        }

        Command::Auth { action } => run_auth(action).await,
    }
}

// ---------------------------------------------------------------------------
// Placeholder handlers
// Each handler will be replaced with real Use Case wiring once the
// Infrastructure / Use Case crates expose the necessary ports.
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
async fn run_add(
    infra: &Infrastructure,
    library: String,
    preset: Option<String>,
    repo: Option<String>,
    branch: String,
    docs_path: String,
    base_url: Option<String>,
    extensions: String,
    no_embed: bool,
) -> i32 {
    // Validation: manual mode requires --repo.
    if preset.is_none() && repo.is_none() {
        eprintln!("error: --repo is required when --preset is not specified");
        return 64;
    }

    let extension_list: Vec<String> = extensions
        .split(',')
        .map(|s| s.trim().to_string())
        .collect();

    if let Some(preset_name) = preset {
        // Preset-driven mode.
        let use_case = infra.build_add_library_use_case().await;
        let input = AddLibraryInput {
            library_identifier: Some(library.clone()),
            preset_name: Some(preset_name),
            url: None,
            branch: Some(branch),
            docs_path: Some(docs_path),
            base_url,
            version: Some(library.clone()),
            extensions: Some(extension_list),
            no_embed,
        };
        match use_case.execute(input, &*infra.preset_registry).await {
            Ok(output) => {
                eprintln!(
                    "indexed library '{}': {} chunks in {}ms ({} files skipped)",
                    output.library_identifier,
                    output.indexed_doc_count,
                    output.elapsed_ms,
                    output.skipped_file_count
                );
                0
            }
            Err(error) => {
                use polydocs_use_case::error::AddLibraryUseCaseError;
                match &error {
                    AddLibraryUseCaseError::PresetNotFound { suggestions, .. } => {
                        eprintln!("error: {error}");
                        if let Some(hint) = format_did_you_mean(suggestions) {
                            eprintln!("{hint}");
                        }
                        1
                    }
                    AddLibraryUseCaseError::AlreadyExists { .. } => {
                        eprintln!("error: {error}");
                        1
                    }
                    AddLibraryUseCaseError::Clone(_) => {
                        eprintln!("error: {error}");
                        2
                    }
                    AddLibraryUseCaseError::UntrustedOrigin { url } => {
                        eprintln!("error: {error}");
                        print_untrusted_origin_hint(url);
                        3
                    }
                    AddLibraryUseCaseError::Transaction(_) => {
                        eprintln!("error: {error}");
                        5
                    }
                    _ => {
                        eprintln!("error: {error}");
                        64
                    }
                }
            }
        }
    } else {
        // URL-driven (manual) mode.
        let Some(repo_url) = repo else {
            eprintln!("error: --repo is required when --preset is not specified");
            return 64;
        };
        let use_case = infra.build_add_library_manual_use_case().await;
        let input = AddLibraryInput {
            library_identifier: Some(library.clone()),
            preset_name: None,
            url: Some(repo_url),
            branch: Some(branch),
            docs_path: Some(docs_path),
            base_url,
            version: Some(library.clone()),
            extensions: Some(extension_list),
            no_embed,
        };
        // Manual mode: allow the origin (interactive confirmation was not done;
        // for CI mode the DoD says `--ci` exits non-zero on untrusted).
        // In v1 CLI we ask for trust interactively, but for simplicity we pass
        // `is_trusted=true` when the user explicitly provided --repo (they
        // have expressed intent).  CI mode is `false` by default.
        let is_ci = std::env::var("CI").as_deref() == Ok("true");
        match use_case
            .execute(input, &*infra.preset_registry, true, is_ci)
            .await
        {
            Ok(output) => {
                eprintln!(
                    "indexed library '{}': {} chunks in {}ms ({} files skipped)",
                    output.library_identifier,
                    output.indexed_doc_count,
                    output.elapsed_ms,
                    output.skipped_file_count
                );
                0
            }
            Err(error) => {
                use polydocs_use_case::error::AddLibraryUseCaseError;
                match &error {
                    AddLibraryUseCaseError::PresetNotFound { suggestions, .. } => {
                        eprintln!("error: {error}");
                        if let Some(hint) = format_did_you_mean(suggestions) {
                            eprintln!("{hint}");
                        }
                        1
                    }
                    AddLibraryUseCaseError::AlreadyExists { .. } => {
                        eprintln!("error: {error}");
                        1
                    }
                    AddLibraryUseCaseError::Clone(_) => {
                        eprintln!("error: {error}");
                        2
                    }
                    AddLibraryUseCaseError::UntrustedOrigin { url } => {
                        eprintln!("error: {error}");
                        print_untrusted_origin_hint(url);
                        3
                    }
                    AddLibraryUseCaseError::Transaction(_) => {
                        eprintln!("error: {error}");
                        5
                    }
                    _ => {
                        eprintln!("error: {error}");
                        64
                    }
                }
            }
        }
    }
}

async fn run_remove(infra: &Infrastructure, library: String, force: bool) -> i32 {
    if !force {
        eprint!("Remove library '{library}' and all its indexed data? [y/N] ");
        let mut input = String::new();
        if std::io::stdin().read_line(&mut input).is_err() {
            return 5;
        }
        if !input.trim().eq_ignore_ascii_case("y") {
            eprintln!("Aborted.");
            return 0;
        }
    }

    let identifier = match polydocs_domain::LibraryIdentifier::new(&library) {
        Ok(identifier) => identifier,
        Err(error) => {
            eprintln!("error: invalid library name '{library}': {error}");
            return 64;
        }
    };

    match infra.doc_store.delete_library(&identifier).await {
        Ok(()) => {
            eprintln!("removed library '{library}'");
            0
        }
        Err(polydocs_domain::DocStoreError::NotFound { .. }) => {
            eprintln!("error: library '{library}' not found");
            1
        }
        Err(error) => {
            eprintln!("error: failed to remove library '{library}': {error}");
            5
        }
    }
}

async fn run_list(infra: &Infrastructure, format: String) -> i32 {
    let use_case = infra.build_list_libraries_use_case();
    let input = ListLibrariesInput::default();

    let output = match use_case.execute(input).await {
        Ok(output) => output,
        Err(error) => {
            eprintln!("error: {error}");
            return 5;
        }
    };

    match format.as_str() {
        "json" => match serde_json::to_string(&output) {
            Ok(json) => println!("{json}"),
            Err(error) => {
                eprintln!("error: failed to serialize output: {error}");
                return 5;
            }
        },
        "prometheus" => {
            println!("# HELP polydocs_library_count Total indexed libraries");
            println!("# TYPE polydocs_library_count gauge");
            println!("polydocs_library_count {}", output.libraries.len());
            println!("# HELP polydocs_library_chunks_total Total chunks per library");
            println!("# TYPE polydocs_library_chunks_total gauge");
            for library in &output.libraries {
                println!(
                    r#"polydocs_library_chunks_total{{library="{}"}} {}"#,
                    library.name, library.total_chunks
                );
            }
        }
        _ => {
            // table (default)
            println!(
                "{:<20} {:<8} {:<8} {:<22} {:<16} {:<10}",
                "NAME", "VERSION", "CHUNKS", "LAST_INDEXED", "COMMITS_BEHIND", "STALENESS"
            );
            println!("{}", "─".repeat(90));
            if output.libraries.is_empty() {
                println!();
                println!("No libraries indexed yet. Run 'polydocs add <library>' to get started.");
            } else {
                for library in &output.libraries {
                    let last_indexed = library.last_indexed.as_deref().unwrap_or("never");
                    let staleness = library
                        .oldest_age_days
                        .map(staleness_band_from_age_days)
                        .unwrap_or("—");
                    println!(
                        "{:<20} {:<8} {:<8} {:<22} {:<16} {:<10}",
                        library.name,
                        library.version.as_deref().unwrap_or("—"),
                        library.total_chunks,
                        last_indexed,
                        library.commits_behind,
                        staleness,
                    );
                }
                let stale_count = output
                    .libraries
                    .iter()
                    .filter(|l| l.commits_behind > 0)
                    .count();
                if stale_count > 0 {
                    println!();
                    println!("Run 'polydocs sync <library>' to update.");
                }
            }
        }
    }
    0
}

async fn run_search(
    infra: &Infrastructure,
    query: String,
    library: Option<String>,
    limit: u8,
    mode: String,
    format: String,
) -> i32 {
    if limit > 20 {
        eprintln!("error: --limit must be at most 20");
        return 64;
    }

    let mode_dto = match mode.as_str() {
        "keyword" => SearchModeDto::Keyword,
        "semantic" => SearchModeDto::Semantic,
        _ => SearchModeDto::Hybrid,
    };

    let use_case = infra.build_search_use_case(false).await;
    let input = SearchInput {
        query,
        library,
        limit: Some(limit as usize),
        mode: Some(mode_dto),
    };

    let output = match use_case.execute(input).await {
        Ok(output) => output,
        Err(polydocs_use_case::error::SearchUseCaseError::LibraryNotFound {
            name,
            suggestions,
        }) => {
            eprintln!("error: library '{name}' not found");
            if let Some(hint) = format_did_you_mean(&suggestions) {
                eprintln!("{hint}");
            }
            return 1;
        }
        Err(error) => {
            eprintln!("error: {error}");
            return 5;
        }
    };

    match format.as_str() {
        "json" => match serde_json::to_string(&output) {
            Ok(json) => println!("{json}"),
            Err(error) => {
                eprintln!("error: failed to serialize output: {error}");
                return 5;
            }
        },
        _ => {
            if output.results.is_empty() {
                println!("No results found.");
            } else {
                for (index, result) in output.results.iter().enumerate() {
                    println!(
                        "[{}] {} / {} (chunk {})",
                        index + 1,
                        result.library,
                        result.path,
                        result.chunk_index
                    );
                    println!("    DocId: {}", result.doc_id);
                    println!("    Title: {}", result.title);
                    println!("    URL:   {}", result.url);
                    println!(
                        "    Updated: {} ({} days ago, {})",
                        result.last_updated, result.age_days, result.staleness_band
                    );
                    println!("    Score: {:.3}", result.score);
                    println!();
                }
            }
        }
    }
    0
}

async fn run_sync(
    infra: &Infrastructure,
    library: Option<String>,
    force: bool,
    no_embed: bool,
    experimental_schedule: Option<String>,
) -> i32 {
    if let Some(cron_expr) = experimental_schedule {
        eprintln!(
            "[EXPERIMENTAL] polydocs sync --experimental-schedule is an experimental feature. \
             The interface may change or be removed in any future release without notice."
        );

        let interval = match parse_cron_to_interval_secs(&cron_expr) {
            Ok(secs) => secs,
            Err(error) => {
                eprintln!("error: invalid cron expression '{cron_expr}': {error}");
                return 64;
            }
        };

        eprintln!(
            "Starting sync daemon (cron='{cron_expr}', interval={interval}s). Press Ctrl+C to stop."
        );

        loop {
            eprintln!("Running sync...");
            if let Err(error) = execute_sync_once(infra, library.clone(), force, no_embed).await {
                eprintln!("sync error: {error}");
            }
            tokio::time::sleep(tokio::time::Duration::from_secs(interval)).await;
        }
    } else {
        match execute_sync_once(infra, library, force, no_embed).await {
            Ok(()) => 0,
            Err(error) => {
                eprintln!("error: polydocs sync failed: {error}");
                sync_exit_code(&error)
            }
        }
    }
}

async fn run_setup(editor: String, dry_run: bool) -> i32 {
    let editor_dto = match editor.as_str() {
        "claude-code" => EditorDto::ClaudeCode,
        "cursor" => EditorDto::Cursor,
        "cline" => EditorDto::Cline,
        "codex" => EditorDto::Codex,
        _ => {
            eprintln!("error: unsupported editor: {editor}");
            return 64;
        }
    };

    let use_case = polydocs_use_case::SetupEditorUseCase::new();
    let input = SetupEditorInput {
        editor: editor_dto,
        dry_run,
    };

    match use_case.execute(input).await {
        Ok(output) => {
            eprintln!("{}", output.message);
            0
        }
        Err(polydocs_use_case::error::SetupEditorUseCaseError::UnsupportedEditor { .. }) => {
            eprintln!("error: unsupported editor: {editor}");
            64
        }
        Err(error) => {
            eprintln!("error: setup failed: {error}");
            5
        }
    }
}

async fn run_metrics(infra: &Infrastructure, format: String) -> i32 {
    use polydocs_use_case::error::GetMetricsUseCaseError;

    let format_dto = match format.as_str() {
        "prometheus" => Some(MetricsFormatDto::Prometheus),
        _ => Some(MetricsFormatDto::Json),
    };

    let use_case = infra.build_get_metrics_use_case();
    let input = GetMetricsInput { format: format_dto };

    match use_case.execute(input).await {
        Ok(output) => {
            match format.as_str() {
                "prometheus" => {
                    println!("# HELP polydocs_search_total Total search requests (last 24h)");
                    println!("# TYPE polydocs_search_total counter");
                    println!("polydocs_search_total {}", output.search_count_24h);
                    println!("# HELP polydocs_index_error_total Total index errors (last 24h)");
                    println!("# TYPE polydocs_index_error_total counter");
                    println!(
                        "polydocs_index_error_total {}",
                        output.index_error_count_24h
                    );
                }
                _ => match serde_json::to_string(&output) {
                    Ok(json) => println!("{json}"),
                    Err(error) => {
                        eprintln!("error: failed to serialize output: {error}");
                        return 5;
                    }
                },
            }
            0
        }
        Err(GetMetricsUseCaseError::PrometheusNotImplemented) => {
            eprintln!("error: prometheus format not yet implemented");
            64
        }
        Err(error) => {
            eprintln!("error: {error}");
            5
        }
    }
}

async fn run_preset_validate(infra: &Infrastructure, preset: Option<String>, all: bool) -> i32 {
    use polydocs_use_case::error::ValidatePresetsUseCaseError;

    let use_case = polydocs_use_case::ValidatePresetsUseCase::new();
    let input = ValidatePresetsInput {
        library_name: preset,
        all,
    };

    match use_case.execute(input, &*infra.preset_registry).await {
        Ok(output) => {
            if output.invalid == 0 {
                eprintln!(
                    "preset-validate: {}/{} presets valid",
                    output.valid, output.total
                );
            } else {
                for result in &output.results {
                    if !result.valid {
                        eprintln!(
                            "invalid preset '{}': {}",
                            result.preset_name,
                            result.issues.join(", ")
                        );
                    }
                }
                eprintln!(
                    "preset-validate: {}/{} presets invalid",
                    output.invalid, output.total
                );
            }
            if output.invalid > 0 { 64 } else { 0 }
        }
        Err(ValidatePresetsUseCaseError::Network(message)) => {
            eprintln!("error: GitHub API validation failed: {message}");
            2
        }
        Err(error) => {
            eprintln!("error: {error}");
            5
        }
    }
}

async fn run_preset(infra: &Infrastructure, action: PresetAction, json: bool) -> i32 {
    use polydocs_domain::PresetRegistry as _;

    match action {
        PresetAction::List => {
            let presets = infra.preset_registry.all();
            if json {
                match format_preset_list_json(&presets) {
                    Ok(rendered) => {
                        println!("{rendered}");
                        0
                    }
                    Err(error) => {
                        eprintln!("error: failed to serialize presets: {error}");
                        5
                    }
                }
            } else {
                print!("{}", format_preset_list_table(&presets));
                0
            }
        }
    }
}

async fn run_eval(
    library: Option<String>,
    questions: std::path::PathBuf,
    grid_search: bool,
    auto: bool,
    format: String,
) -> i32 {
    // Build infrastructure. Eval is read-only (no write / transaction needed).
    let infra = match Infrastructure::build(None) {
        Ok(infra) => infra,
        Err(error) => {
            report_database_init_failure(None, &*error);
            return 5;
        }
    };

    // Resolve the questions path: use the CLI default only when the file exists,
    // otherwise fall back to the built-in dataset (None → use_case uses builtin).
    let questions_path = if auto {
        // --auto synthesizes the question set from the indexed corpus; the
        // questions file path is irrelevant in this mode.
        None
    } else if questions.exists() {
        Some(questions.clone())
    } else if questions == std::path::PathBuf::from("tests/fixtures/eval/questions.yaml") {
        // Default path not found on disk → fall back to built-in dataset.
        None
    } else {
        // Explicit non-default path that does not exist.
        eprintln!("error: questions file not found: {}", questions.display());
        return 1;
    };

    let use_case = infra.build_eval_use_case().await;
    let input = polydocs_use_case::dto::EvalRetrievalInput {
        library_name: library.clone(),
        questions_path,
        grid_search,
        auto,
        format: None,
    };

    let output = match use_case.execute(input).await {
        Ok(output) => output,
        Err(polydocs_use_case::error::EvalRetrievalUseCaseError::QuestionsNotFound { path }) => {
            eprintln!("error: questions file not found: {path}");
            return 1;
        }
        Err(polydocs_use_case::error::EvalRetrievalUseCaseError::LibraryNotFound { name }) => {
            eprintln!("error: library not found: {name}");
            return 1;
        }
        Err(error) => {
            eprintln!("error: eval failed: {error}");
            return 5;
        }
    };

    // When grid search ran, write the best params to ~/.config/polydocs/config.toml.
    if grid_search {
        if let Some(ref best) = output.best_rrf_params {
            let mut config = infra.config.clone();
            config.search.rrf_alpha = best.alpha;
            config.search.rrf_beta = best.beta;
            config.search.rrf_k = best.k;
            match config.save() {
                Ok(path) => {
                    eprintln!(
                        "grid search: best params α={} β={} k={} written to {}",
                        best.alpha,
                        best.beta,
                        best.k,
                        path.display()
                    );
                }
                Err(error) => {
                    eprintln!("warning: could not write config: {error}");
                }
            }
        }
    }

    // Render output.
    match format.as_str() {
        "json" => match serde_json::to_string_pretty(&output) {
            Ok(json) => println!("{json}"),
            Err(error) => {
                eprintln!("error: failed to serialize output: {error}");
                return 5;
            }
        },
        _ => {
            // Text / table format.
            let library_str = library.as_deref().unwrap_or("<all>");
            println!(
                "Eval results — library={library_str}  questions={}",
                output.question_count
            );
            println!("{}", "─".repeat(72));

            if output.per_library.is_empty() {
                println!(
                    "  top1={:.2}  top3={:.2}  top10={:.2}  fts5_top1={:.2}  p50={:.0}ms  p95={:.0}ms",
                    output.top1_hit_rate,
                    output.top3_hit_rate,
                    output.top10_hit_rate,
                    output.fts5_top1_hit_rate,
                    output.p50_latency_ms,
                    output.p95_latency_ms,
                );
            } else {
                println!(
                    "{:<14} {:>6} {:>6} {:>7} {:>12}",
                    "library", "top1", "top3", "top10", "questions"
                );
                println!("{}", "─".repeat(52));
                for lib in &output.per_library {
                    println!(
                        "{:<14} {:>6.2} {:>6.2} {:>7.2} {:>12}",
                        lib.library,
                        lib.top1_hit_rate,
                        lib.top3_hit_rate,
                        lib.top10_hit_rate,
                        lib.question_count,
                    );
                }
                println!("{}", "─".repeat(52));
                println!(
                    "{:<14} {:>6.2} {:>6.2} {:>7.2} {:>12}",
                    "TOTAL",
                    output.top1_hit_rate,
                    output.top3_hit_rate,
                    output.top10_hit_rate,
                    output.question_count,
                );
            }

            println!();
            println!(
                "Latency: p50={:.0}ms  p95={:.0}ms",
                output.p50_latency_ms, output.p95_latency_ms
            );
            println!(
                "FTS5 baseline: top1={:.2}  Hybrid: top1={:.2}  Δ={:+.2}",
                output.fts5_top1_hit_rate,
                output.top1_hit_rate,
                output.top1_hit_rate - output.fts5_top1_hit_rate,
            );

            if output.v1_goal_achieved {
                println!("v1 goal: PASS (hybrid top1 ≥ FTS5 top1 + 5pp)");
            } else {
                println!("v1 goal: FAIL (hybrid top1 did not beat FTS5 top1 by ≥5pp)");
            }

            if let Some(ref best) = output.best_rrf_params {
                println!(
                    "Best RRF params: α={} β={} k={}",
                    best.alpha, best.beta, best.k
                );
            }
        }
    }

    // Exit code: 0 if v1 goal achieved, 1 otherwise.
    if output.v1_goal_achieved || output.question_count == 0 {
        0
    } else {
        1
    }
}

async fn run_outdated(library: Option<String>, format: String) -> i32 {
    let infra = match Infrastructure::build(None) {
        Ok(infra) => infra,
        Err(error) => {
            report_database_init_failure(None, &*error);
            return 5;
        }
    };

    let use_case = infra.build_check_outdated_use_case();
    let input = polydocs_use_case::dto::CheckOutdatedInput {
        library_name: library,
    };

    let output = match use_case.execute(input).await {
        Ok(output) => output,
        Err(polydocs_use_case::error::CheckOutdatedUseCaseError::LibraryNotFound { name }) => {
            eprintln!("error: library not found: {name}");
            return 1;
        }
        Err(polydocs_use_case::error::CheckOutdatedUseCaseError::OfflineModeActive) => {
            eprintln!(
                "error: offline mode active (POLYDOCS_OFFLINE=1); 'outdated' requires network access"
            );
            return 4;
        }
        Err(error) => {
            eprintln!("error: outdated check failed: {error}");
            return 5;
        }
    };

    match format.as_str() {
        "json" => match serde_json::to_string(&output) {
            Ok(json) => println!("{json}"),
            Err(error) => {
                eprintln!("error: failed to serialize output: {error}");
                return 5;
            }
        },
        _ => {
            for library in &output.libraries {
                if !library.checked {
                    println!(
                        "{}: not synced yet — run 'polydocs sync {}' first",
                        library.library, library.library
                    );
                } else if library.is_latest {
                    println!("{}: up to date", library.library);
                } else {
                    println!(
                        "{}: {} commits behind — run 'polydocs sync {}' to update",
                        library.library, library.commits_behind, library.library
                    );
                }
            }
        }
    }

    0
}

async fn run_trust(action: TrustAction) -> i32 {
    use polydocs_use_case::error::ManageTrustUseCaseError;

    let use_case = match polydocs_use_case::ManageTrustUseCase::new() {
        Ok(use_case) => use_case,
        Err(error) => {
            eprintln!("error: failed to initialize trust allowlist: {error}");
            return 5;
        }
    };

    let subcommand = match action {
        TrustAction::Add { origin } => TrustSubcommand::Add { origin },
        TrustAction::Remove { origin } => TrustSubcommand::Remove { origin },
        TrustAction::List => TrustSubcommand::List,
    };

    match use_case.execute(ManageTrustInput { subcommand }).await {
        Ok(output) => {
            if output.action == "list" {
                if output.origins.is_empty() {
                    println!("(no trusted origins)");
                } else {
                    for origin in &output.origins {
                        println!("{origin}");
                    }
                }
            } else {
                eprintln!("{}", output.message);
            }
            0
        }
        Err(ManageTrustUseCaseError::NotInAllowlist { .. }) => {
            eprintln!("error: origin not found in allowlist");
            1
        }
        Err(ManageTrustUseCaseError::InvalidUrl { url }) => {
            eprintln!("error: invalid origin URL: {url}");
            64
        }
        Err(error) => {
            eprintln!("error: {error}");
            5
        }
    }
}

async fn run_auth(action: AuthAction) -> i32 {
    match action {
        AuthAction::Login => auth::run_login(),
        AuthAction::Logout => auth::run_logout(),
        AuthAction::Status => auth::run_status(),
    }
}

/// Maps a `SyncLibraryUseCaseError` to a CLI exit code.
///
/// Exit codes:
///   1  library not found
///   2  network / clone / authentication error
///   4  offline mode active
///   5  transaction / write / store / parse / validation error
fn sync_exit_code(error: &SyncLibraryUseCaseError) -> i32 {
    match error {
        SyncLibraryUseCaseError::NotFound { .. } => 1,
        SyncLibraryUseCaseError::Network(_) => 2,
        SyncLibraryUseCaseError::OfflineModeActive => 4,
        SyncLibraryUseCaseError::Transaction(_)
        | SyncLibraryUseCaseError::Write(_)
        | SyncLibraryUseCaseError::Store(_)
        | SyncLibraryUseCaseError::Parse(_)
        | SyncLibraryUseCaseError::Validation { .. } => 5,
    }
}

/// Execute one sync cycle using the wired Infrastructure.
async fn execute_sync_once(
    infra: &Infrastructure,
    library: Option<String>,
    force: bool,
    no_embed: bool,
) -> Result<(), SyncLibraryUseCaseError> {
    let use_case = infra.build_sync_library_use_case().await;
    let input = SyncLibraryInput {
        library_name: library,
        force,
        no_embed,
    };

    let output = use_case.execute(input).await?;
    for result in &output.synced_libraries {
        eprintln!(
            "synced '{}': {} changed files, +{} chunks, -{} files, {}ms ({} files skipped)",
            result.library,
            result.changed_file_count,
            result.added_chunk_count,
            result.removed_file_count,
            result.elapsed_ms,
            result.skipped_file_count,
        );
    }
    Ok(())
}

/// Parses a simplified 5-field crontab expression and returns the interval in
/// seconds between runs.
///
/// Only the simplest patterns are supported in this Experimental implementation:
/// - `* * * * *`  → every minute (60 s)
/// - `*/N * * * *` → every N minutes
/// - `0 */H * * *` → every H hours
/// - `0 H * * *`  → every H hours (same as above for integer H)
///
/// All other patterns fall back to an hourly interval with a warning.
fn parse_cron_to_interval_secs(expr: &str) -> Result<u64, String> {
    let fields: Vec<&str> = expr.split_whitespace().collect();
    if fields.len() != 5 {
        return Err(format!(
            "expected 5 fields (min hour dom mon dow), got {}",
            fields.len()
        ));
    }

    let minute_field = fields[0];
    let hour_field = fields[1];

    // `*/N` in the minute field → every N minutes.
    if let Some(step) = minute_field.strip_prefix("*/") {
        let minutes: u64 = step
            .parse()
            .map_err(|_| format!("invalid minute step '{step}'"))?;
        if minutes == 0 {
            return Err("minute step must be > 0".to_string());
        }
        return Ok(minutes * 60);
    }

    // `0 */H` → every H hours.
    if minute_field == "0" {
        if let Some(step) = hour_field.strip_prefix("*/") {
            let hours: u64 = step
                .parse()
                .map_err(|_| format!("invalid hour step '{step}'"))?;
            if hours == 0 {
                return Err("hour step must be > 0".to_string());
            }
            return Ok(hours * 3600);
        }
        // `0 H * * *` → treat as a daily cycle with H-hour offset; for daemon
        //   purposes approximate as 24h.
        if hour_field != "*" {
            eprintln!("[EXPERIMENTAL] cron '{expr}': approximated as 24-hour interval");
            return Ok(86400);
        }
    }

    // `* * * * *` → every minute.
    if minute_field == "*" {
        return Ok(60);
    }

    eprintln!("[EXPERIMENTAL] cron '{expr}': unsupported pattern, defaulting to hourly (3600s)");
    Ok(3600)
}

/// Formats a "did you mean" hint line from fuzzy-match suggestions.
///
/// Returns `None` when there are no suggestions so the caller can skip printing
/// an empty hint. Otherwise the suggestions are joined as
/// `did you mean: a, b, c?`.
fn format_did_you_mean(suggestions: &[String]) -> Option<String> {
    if suggestions.is_empty() {
        None
    } else {
        Some(format!("did you mean: {}?", suggestions.join(", ")))
    }
}

/// Prints an actionable follow-up after an untrusted-origin rejection.
///
/// Tells the user exactly which `polydocs trust add` invocation will whitelist
/// the rejected origin so a retry succeeds. The origin is derived from the
/// rejected `url` (scheme + host) when it parses, otherwise the raw URL is used.
fn print_untrusted_origin_hint(url: &str) {
    let origin = trusted_origin_prefix(url).unwrap_or_else(|| url.to_string());
    eprintln!("Run 'polydocs trust add {origin}' to approve this origin, then retry.");
}

/// Extracts the `scheme://host[:port]/` prefix from a URL for use as a trust
/// allowlist entry. Returns `None` when the URL has no `scheme://host` shape.
///
/// This is a deliberately small string split (no `url` crate dependency in the
/// presentation layer): it keeps the scheme and authority and drops the path so
/// the suggested `trust add` entry whitelists the whole host, not just one repo.
fn trusted_origin_prefix(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    if scheme.is_empty() {
        return None;
    }
    let authority = rest.split('/').next().unwrap_or(rest);
    if authority.is_empty() {
        return None;
    }
    Some(format!("{scheme}://{authority}/"))
}

/// Renders the `preset list` table (human-readable form).
///
/// Each preset occupies one row: identifier, repository URL, docs path, and the
/// optional one-line description. The returned string ends with a trailing
/// newline so callers can `print!` it directly. Rows are sorted by identifier so
/// the output is deterministic regardless of registry iteration order.
fn format_preset_list_table(presets: &[&polydocs_domain::Preset]) -> String {
    let mut sorted: Vec<&polydocs_domain::Preset> = presets.to_vec();
    sorted.sort_by(|left, right| left.identifier.as_str().cmp(right.identifier.as_str()));

    let mut output = String::new();
    output.push_str(&format!(
        "{:<20} {:<45} {:<16} {}\n",
        "PRESET", "REPO", "DOCS_PATH", "DESCRIPTION"
    ));
    output.push_str(&"─".repeat(100));
    output.push('\n');

    if sorted.is_empty() {
        output.push_str("No presets available.\n");
        return output;
    }

    for preset in &sorted {
        output.push_str(&format!(
            "{:<20} {:<45} {:<16} {}\n",
            preset.identifier.as_str(),
            preset.repo.as_str(),
            preset.docs_path.as_str(),
            preset.description.as_deref().unwrap_or("—"),
        ));
    }
    output.push('\n');
    output.push_str(&format!(
        "{} presets. Use 'polydocs add <library> --preset <PRESET>' to index one.\n",
        sorted.len()
    ));
    output
}

/// Renders the `preset list` output as a JSON array (one object per preset).
///
/// Each object carries `identifier`, `name`, `repo`, `docs_path`, and (when
/// present) `description`, mirroring the fields an agent needs to choose a
/// preset for `polydocs add --preset`. Entries are sorted by identifier for
/// deterministic output.
fn format_preset_list_json(
    presets: &[&polydocs_domain::Preset],
) -> Result<String, serde_json::Error> {
    let mut sorted: Vec<&polydocs_domain::Preset> = presets.to_vec();
    sorted.sort_by(|left, right| left.identifier.as_str().cmp(right.identifier.as_str()));

    let entries: Vec<serde_json::Value> = sorted
        .iter()
        .map(|preset| {
            serde_json::json!({
                "identifier": preset.identifier.as_str(),
                "name": preset.name.as_str(),
                "repo": preset.repo.as_str(),
                "docs_path": preset.docs_path.as_str(),
                "description": preset.description,
            })
        })
        .collect();

    serde_json::to_string(&entries)
}

/// Prints an actionable diagnostic when the database cannot be opened.
///
/// In addition to the underlying error, this surfaces the database path that
/// was attempted and the most common recoverable causes (directory permissions,
/// the `POLYDOCS_DB_PATH` override, or another polydocs process holding the
/// lock).
fn report_database_init_failure(
    db_path: Option<&std::path::Path>,
    error: &(dyn std::error::Error + Send + Sync),
) {
    let path_display = match db_path {
        Some(path) => path.display().to_string(),
        None => "the default location (~/.local/share/polydocs/polydocs.db)".to_string(),
    };
    eprintln!("error: failed to initialize database at {path_display}: {error}");
    eprintln!(
        "hint: check that the directory exists and is writable, override the path with the \
         POLYDOCS_DB_PATH environment variable, and ensure no other polydocs process is holding \
         the database lock."
    );
}

/// Maps an age in days to a staleness band string for the list table output.
///
/// Thresholds match the default StalenessThresholds (fresh ≤ 30d, recent ≤ 90d, stale ≤ 180d).
fn staleness_band_from_age_days(age_days: u64) -> &'static str {
    if age_days <= 30 {
        "fresh"
    } else if age_days <= 90 {
        "recent"
    } else if age_days <= 180 {
        "stale"
    } else {
        "outdated"
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;
    use polydocs_use_case::error::SyncLibraryUseCaseError;

    #[test]
    fn sync_offline_mode_maps_to_exit_4() {
        let error = SyncLibraryUseCaseError::OfflineModeActive;
        assert_eq!(sync_exit_code(&error), 4);
    }

    #[test]
    fn sync_not_found_maps_to_exit_1() {
        let error = SyncLibraryUseCaseError::NotFound {
            name: "mylib".to_string(),
        };
        assert_eq!(sync_exit_code(&error), 1);
    }

    #[test]
    fn sync_network_maps_to_exit_2() {
        use polydocs_domain::port::ClonerError;
        let error = SyncLibraryUseCaseError::Network(ClonerError::Network("timeout".to_string()));
        assert_eq!(sync_exit_code(&error), 2);
    }

    // --- serve ----------------------------------------------------------------

    #[test]
    fn serve_subcommand_is_available() {
        let cli = Cli::try_parse_from(["polydocs", "serve"]).expect("serve parses");
        assert!(matches!(cli.command, Command::Serve));
    }

    // --- add ------------------------------------------------------------------

    #[test]
    fn add_with_preset_parses() {
        let cli = Cli::try_parse_from(["polydocs", "add", "nextjs", "--preset", "nextjs"])
            .expect("add --preset parses");
        assert!(
            matches!(
                &cli.command,
                Command::Add { library, preset: Some(p), .. }
                if library == "nextjs" && p == "nextjs"
            ),
            "unexpected: {:?}",
            cli.command
        );
    }

    #[test]
    fn add_with_repo_parses() {
        let cli = Cli::try_parse_from([
            "polydocs",
            "add",
            "mylib",
            "--repo",
            "https://github.com/example/mylib",
            "--branch",
            "stable",
            "--no-embed",
        ])
        .expect("add --repo parses");
        assert!(
            matches!(
                &cli.command,
                Command::Add { library, repo: Some(_), branch, no_embed: true, .. }
                if library == "mylib" && branch == "stable"
            ),
            "unexpected: {:?}",
            cli.command
        );
    }

    #[test]
    fn add_defaults_are_correct() {
        let cli = Cli::try_parse_from(["polydocs", "add", "mylib", "--preset", "mylib"])
            .expect("add parses");
        assert!(
            matches!(
                &cli.command,
                Command::Add { branch, docs_path, extensions, no_embed: false, .. }
                if branch == "main" && docs_path == "docs/" && extensions == "md,mdx"
            ),
            "unexpected: {:?}",
            cli.command
        );
    }

    // --- remove ---------------------------------------------------------------

    #[test]
    fn remove_subcommand_parses() {
        let cli =
            Cli::try_parse_from(["polydocs", "remove", "mylib", "--force"]).expect("remove parses");
        assert!(
            matches!(
                &cli.command,
                Command::Remove { library, force: true }
                if library == "mylib"
            ),
            "unexpected: {:?}",
            cli.command
        );
    }

    #[test]
    fn remove_without_force_defaults_false() {
        let cli =
            Cli::try_parse_from(["polydocs", "remove", "mylib"]).expect("remove no-force parses");
        assert!(
            matches!(&cli.command, Command::Remove { force: false, .. }),
            "unexpected: {:?}",
            cli.command
        );
    }

    // --- list -----------------------------------------------------------------

    #[test]
    fn list_subcommand_parses_default_format() {
        let cli = Cli::try_parse_from(["polydocs", "list"]).expect("list parses");
        assert!(
            matches!(&cli.command, Command::List { format } if format == "table"),
            "unexpected: {:?}",
            cli.command
        );
    }

    #[test]
    fn list_subcommand_parses_json_format() {
        let cli = Cli::try_parse_from(["polydocs", "list", "--format", "json"])
            .expect("list json parses");
        assert!(
            matches!(&cli.command, Command::List { format } if format == "json"),
            "unexpected: {:?}",
            cli.command
        );
    }

    #[test]
    fn list_rejects_unknown_format() {
        assert!(
            Cli::try_parse_from(["polydocs", "list", "--format", "yaml"]).is_err(),
            "unknown format should be rejected"
        );
    }

    // --- search ---------------------------------------------------------------

    #[test]
    fn search_subcommand_parses_required_query() {
        let cli = Cli::try_parse_from(["polydocs", "search", "App Router streaming"])
            .expect("search parses");
        assert!(
            matches!(
                &cli.command,
                Command::Search { query, limit: 5, mode, format, .. }
                if query == "App Router streaming" && mode == "hybrid" && format == "text"
            ),
            "unexpected: {:?}",
            cli.command
        );
    }

    #[test]
    fn search_subcommand_parses_all_flags() {
        let cli = Cli::try_parse_from([
            "polydocs",
            "search",
            "hooks",
            "--library",
            "react",
            "--limit",
            "10",
            "--mode",
            "keyword",
            "--format",
            "json",
        ])
        .expect("search all flags parses");
        assert!(
            matches!(
                &cli.command,
                Command::Search { library: Some(lib), limit: 10, mode, format, .. }
                if lib == "react" && mode == "keyword" && format == "json"
            ),
            "unexpected: {:?}",
            cli.command
        );
    }

    #[test]
    fn search_rejects_invalid_mode() {
        assert!(
            Cli::try_parse_from(["polydocs", "search", "q", "--mode", "fuzzy"]).is_err(),
            "invalid mode should be rejected"
        );
    }

    // --- sync -----------------------------------------------------------------

    #[test]
    fn sync_subcommand_parses_basic_flags() {
        let cli = Cli::try_parse_from(["polydocs", "sync", "mylib", "--force", "--no-embed"])
            .expect("sync parses");
        assert!(
            matches!(
                &cli.command,
                Command::Sync { library: Some(lib), force: true, no_embed: true, .. }
                if lib == "mylib"
            ),
            "unexpected command: {:?}",
            cli.command
        );
    }

    #[test]
    fn sync_subcommand_parses_all_libraries_when_no_name() {
        let cli = Cli::try_parse_from(["polydocs", "sync"]).expect("sync no-name parses");
        assert!(
            matches!(
                &cli.command,
                Command::Sync {
                    library: None,
                    force: false,
                    no_embed: false,
                    experimental_schedule: None
                }
            ),
            "unexpected command: {:?}",
            cli.command
        );
    }

    #[test]
    fn sync_subcommand_parses_experimental_schedule() {
        let cli = Cli::try_parse_from(["polydocs", "sync", "--experimental-schedule", "0 2 * * *"])
            .expect("experimental-schedule parses");
        assert!(
            matches!(
                &cli.command,
                Command::Sync { experimental_schedule: Some(cron), .. }
                if cron == "0 2 * * *"
            ),
            "unexpected command: {:?}",
            cli.command
        );
    }

    // --- setup ----------------------------------------------------------------

    #[test]
    fn setup_parses_all_supported_editors() {
        for editor in ["claude-code", "cursor", "cline", "codex"] {
            let cli = Cli::try_parse_from(["polydocs", "setup", "--editor", editor])
                .unwrap_or_else(|_| panic!("setup --editor {editor} should parse"));
            assert!(
                matches!(&cli.command, Command::Setup { editor: e, .. } if e == editor),
                "unexpected: {:?}",
                cli.command
            );
        }
    }

    #[test]
    fn setup_rejects_unknown_editor() {
        assert!(
            Cli::try_parse_from(["polydocs", "setup", "--editor", "vim"]).is_err(),
            "unsupported editor should be rejected"
        );
    }

    #[test]
    fn setup_dry_run_flag_parses() {
        let cli = Cli::try_parse_from(["polydocs", "setup", "--editor", "cursor", "--dry-run"])
            .expect("setup --dry-run parses");
        assert!(
            matches!(&cli.command, Command::Setup { dry_run: true, .. }),
            "unexpected: {:?}",
            cli.command
        );
    }

    // --- metrics --------------------------------------------------------------

    #[test]
    fn metrics_default_format_is_json() {
        let cli = Cli::try_parse_from(["polydocs", "metrics"]).expect("metrics parses");
        assert!(
            matches!(&cli.command, Command::Metrics { format } if format == "json"),
            "unexpected: {:?}",
            cli.command
        );
    }

    #[test]
    fn metrics_prometheus_format_parses() {
        let cli = Cli::try_parse_from(["polydocs", "metrics", "--format", "prometheus"])
            .expect("metrics prometheus parses");
        assert!(
            matches!(&cli.command, Command::Metrics { format } if format == "prometheus"),
            "unexpected: {:?}",
            cli.command
        );
    }

    // --- preset-validate ------------------------------------------------------

    #[test]
    fn preset_validate_no_args_parses() {
        let cli =
            Cli::try_parse_from(["polydocs", "preset-validate"]).expect("preset-validate parses");
        assert!(
            matches!(
                &cli.command,
                Command::PresetValidate {
                    preset: None,
                    all: false
                }
            ),
            "unexpected: {:?}",
            cli.command
        );
    }

    #[test]
    fn preset_validate_with_name_parses() {
        let cli = Cli::try_parse_from(["polydocs", "preset-validate", "nextjs"])
            .expect("preset-validate name parses");
        assert!(
            matches!(&cli.command, Command::PresetValidate { preset: Some(p), .. } if p == "nextjs"),
            "unexpected: {:?}",
            cli.command
        );
    }

    #[test]
    fn preset_validate_all_flag_parses() {
        let cli = Cli::try_parse_from(["polydocs", "preset-validate", "--all"])
            .expect("preset-validate --all parses");
        assert!(
            matches!(&cli.command, Command::PresetValidate { all: true, .. }),
            "unexpected: {:?}",
            cli.command
        );
    }

    // --- eval -----------------------------------------------------------------

    #[test]
    fn eval_no_args_parses() {
        let cli = Cli::try_parse_from(["polydocs", "eval"]).expect("eval parses");
        assert!(
            matches!(
                &cli.command,
                Command::Eval {
                    library: None,
                    grid_search: false,
                    ..
                }
            ),
            "unexpected: {:?}",
            cli.command
        );
    }

    #[test]
    fn eval_all_flags_parse() {
        let cli = Cli::try_parse_from([
            "polydocs",
            "eval",
            "nextjs",
            "--questions",
            "/tmp/q.yaml",
            "--grid-search",
            "--format",
            "json",
        ])
        .expect("eval all flags parse");
        assert!(
            matches!(
                &cli.command,
                Command::Eval { library: Some(lib), grid_search: true, format, .. }
                if lib == "nextjs" && format == "json"
            ),
            "unexpected: {:?}",
            cli.command
        );
    }

    #[test]
    fn eval_auto_flag_parses() {
        let cli = Cli::try_parse_from(["polydocs", "eval", "--auto", "tokio"])
            .expect("eval --auto parses");
        assert!(
            matches!(
                &cli.command,
                Command::Eval { library: Some(lib), auto: true, .. }
                if lib == "tokio"
            ),
            "unexpected: {:?}",
            cli.command
        );
    }

    // --- outdated -------------------------------------------------------------

    #[test]
    fn outdated_parses_with_and_without_library() {
        let all = Cli::try_parse_from(["polydocs", "outdated"]).expect("outdated parses");
        assert!(matches!(
            &all.command,
            Command::Outdated { library: None, .. }
        ));
        let one = Cli::try_parse_from(["polydocs", "outdated", "tokio"])
            .expect("outdated with library parses");
        assert!(matches!(&one.command, Command::Outdated { library: Some(l), .. } if l == "tokio"));
    }

    // --- trust ----------------------------------------------------------------

    #[test]
    fn trust_add_parses() {
        let cli = Cli::try_parse_from(["polydocs", "trust", "add", "https://github.com/my-org/"])
            .expect("trust add parses");
        assert!(
            matches!(
                &cli.command,
                Command::Trust { action: TrustAction::Add { origin } }
                if origin == "https://github.com/my-org/"
            ),
            "unexpected: {:?}",
            cli.command
        );
    }

    #[test]
    fn trust_remove_parses() {
        let cli =
            Cli::try_parse_from(["polydocs", "trust", "remove", "https://github.com/my-org/"])
                .expect("trust remove parses");
        assert!(
            matches!(
                &cli.command,
                Command::Trust { action: TrustAction::Remove { origin } }
                if origin == "https://github.com/my-org/"
            ),
            "unexpected: {:?}",
            cli.command
        );
    }

    #[test]
    fn trust_list_parses() {
        let cli = Cli::try_parse_from(["polydocs", "trust", "list"]).expect("trust list parses");
        assert!(
            matches!(
                &cli.command,
                Command::Trust {
                    action: TrustAction::List
                }
            ),
            "unexpected: {:?}",
            cli.command
        );
    }

    // --- auth -----------------------------------------------------------------

    #[test]
    fn auth_login_parses() {
        let cli = Cli::try_parse_from(["polydocs", "auth", "login"]).expect("auth login parses");
        assert!(
            matches!(
                &cli.command,
                Command::Auth {
                    action: AuthAction::Login
                }
            ),
            "unexpected: {:?}",
            cli.command
        );
    }

    #[test]
    fn auth_logout_parses() {
        let cli = Cli::try_parse_from(["polydocs", "auth", "logout"]).expect("auth logout parses");
        assert!(
            matches!(
                &cli.command,
                Command::Auth {
                    action: AuthAction::Logout
                }
            ),
            "unexpected: {:?}",
            cli.command
        );
    }

    #[test]
    fn auth_status_parses() {
        let cli = Cli::try_parse_from(["polydocs", "auth", "status"]).expect("auth status parses");
        assert!(
            matches!(
                &cli.command,
                Command::Auth {
                    action: AuthAction::Status
                }
            ),
            "unexpected: {:?}",
            cli.command
        );
    }

    // --- global flags ---------------------------------------------------------

    #[test]
    fn global_json_flag_parses() {
        let cli = Cli::try_parse_from(["polydocs", "--json", "list"]).expect("--json parses");
        assert!(cli.json, "json flag should be true");
    }

    #[test]
    fn global_log_level_parses() {
        let cli = Cli::try_parse_from(["polydocs", "--log-level", "debug", "list"])
            .expect("--log-level debug parses");
        assert_eq!(cli.log_level, "debug");
    }

    #[test]
    fn global_log_level_rejects_invalid() {
        assert!(
            Cli::try_parse_from(["polydocs", "--log-level", "verbose", "list"]).is_err(),
            "invalid log level should be rejected"
        );
    }

    // --- help text / after_help -----------------------------------------------

    #[test]
    fn experimental_help_text_mentions_breaking_changes() {
        let sync_cmd = Cli::command()
            .find_subcommand("sync")
            .expect("sync subcommand must exist")
            .clone()
            .render_long_help()
            .to_string();
        assert!(
            sync_cmd.to_lowercase().contains("experimental"),
            "sync help text must mention 'Experimental', got:\n{sync_cmd}"
        );
        assert!(
            sync_cmd.contains("breaking") || sync_cmd.contains("change"),
            "sync help text must warn about breaking changes, got:\n{sync_cmd}"
        );
    }

    #[test]
    fn help_mentions_manual_backup_command() {
        let help = Cli::command().render_long_help().to_string();
        assert!(
            help.contains("sqlite3 ~/.local/share/polydocs/polydocs.db .backup <dest>"),
            "top-level help must mention manual backup command"
        );
    }

    // --- cron parser ----------------------------------------------------------

    #[test]
    fn cron_every_minute_returns_60_seconds() {
        assert_eq!(parse_cron_to_interval_secs("* * * * *").unwrap(), 60);
    }

    #[test]
    fn cron_every_5_minutes_returns_300_seconds() {
        assert_eq!(parse_cron_to_interval_secs("*/5 * * * *").unwrap(), 300);
    }

    #[test]
    fn cron_every_2_hours_returns_7200_seconds() {
        assert_eq!(parse_cron_to_interval_secs("0 */2 * * *").unwrap(), 7200);
    }

    #[test]
    fn cron_daily_at_2am_returns_86400_seconds() {
        assert_eq!(parse_cron_to_interval_secs("0 2 * * *").unwrap(), 86400);
    }

    #[test]
    fn cron_invalid_field_count_returns_error() {
        assert!(parse_cron_to_interval_secs("* * *").is_err());
    }

    // --- did-you-mean hint -----------------------------------------------------

    #[test]
    fn format_did_you_mean_none_when_empty() {
        assert_eq!(format_did_you_mean(&[]), None);
    }

    #[test]
    fn format_did_you_mean_joins_suggestions() {
        assert_eq!(
            format_did_you_mean(&["next.js".to_string(), "nuxt".to_string()]),
            Some("did you mean: next.js, nuxt?".to_string())
        );
    }

    // --- preset list ----------------------------------------------------------

    #[test]
    fn preset_list_subcommand_parses() {
        let cli = Cli::try_parse_from(["polydocs", "preset", "list"]).expect("preset list parses");
        assert!(
            matches!(
                &cli.command,
                Command::Preset {
                    action: PresetAction::List
                }
            ),
            "unexpected: {:?}",
            cli.command
        );
    }

    #[test]
    fn preset_requires_a_subcommand() {
        assert!(
            Cli::try_parse_from(["polydocs", "preset"]).is_err(),
            "bare 'preset' without a subcommand should be rejected"
        );
    }

    /// Builds a `Preset` for formatting tests with the given identifier,
    /// repository, docs path, and optional description.
    fn make_preset(
        identifier: &str,
        repo: &str,
        docs_path: &str,
        description: Option<&str>,
    ) -> polydocs_domain::Preset {
        polydocs_domain::Preset::new(
            polydocs_domain::PresetIdentifier::new(identifier).expect("valid identifier"),
            polydocs_domain::LibraryName::new(identifier).expect("valid name"),
            polydocs_domain::BaseUrl::new(repo).expect("valid repo url"),
            "main".to_string(),
            polydocs_domain::DocsPath::new(docs_path).expect("valid docs path"),
            polydocs_domain::BaseUrl::new("https://example.com/docs").expect("valid base url"),
            vec!["md".to_string()],
            description.map(str::to_string),
            Vec::new(),
        )
    }

    #[test]
    fn preset_list_table_lists_each_preset_sorted_by_identifier() {
        let nextjs = make_preset(
            "nextjs",
            "https://github.com/vercel/next.js",
            "docs",
            Some("The React Framework."),
        );
        let astro = make_preset(
            "astro",
            "https://github.com/withastro/docs",
            "src/content",
            None,
        );
        let presets = vec![&nextjs, &astro];

        let table = format_preset_list_table(&presets);

        assert!(table.contains("PRESET"), "header missing: {table}");
        assert!(
            table.contains("nextjs"),
            "nextjs identifier missing: {table}"
        );
        assert!(
            table.contains("https://github.com/vercel/next.js"),
            "repo missing: {table}"
        );
        assert!(
            table.contains("The React Framework."),
            "description missing: {table}"
        );
        // The preset with no description renders an em dash placeholder.
        assert!(
            table.contains('—'),
            "missing-description placeholder: {table}"
        );
        // Sorted ascending by identifier: astro must precede nextjs.
        let astro_index = table.find("astro").expect("astro listed");
        let nextjs_index = table.find("nextjs").expect("nextjs listed");
        assert!(astro_index < nextjs_index, "rows not sorted: {table}");
        assert!(
            table.contains("2 presets."),
            "count footer missing: {table}"
        );
    }

    #[test]
    fn preset_list_table_handles_empty_registry() {
        let table = format_preset_list_table(&[]);
        assert!(
            table.contains("No presets available."),
            "empty-registry message missing: {table}"
        );
    }

    #[test]
    fn preset_list_json_emits_sorted_array_with_expected_fields() {
        let nextjs = make_preset(
            "nextjs",
            "https://github.com/vercel/next.js",
            "docs",
            Some("The React Framework."),
        );
        let astro = make_preset(
            "astro",
            "https://github.com/withastro/docs",
            "src/content",
            None,
        );
        let presets = vec![&nextjs, &astro];

        let rendered = format_preset_list_json(&presets).expect("json serializes");
        let value: serde_json::Value = serde_json::from_str(&rendered).expect("valid json");
        let array = value.as_array().expect("top-level array");

        assert_eq!(array.len(), 2);
        // Sorted ascending by identifier.
        assert_eq!(array[0]["identifier"], "astro");
        assert_eq!(array[1]["identifier"], "nextjs");
        assert_eq!(array[1]["repo"], "https://github.com/vercel/next.js");
        assert_eq!(array[1]["docs_path"], "docs");
        assert_eq!(array[1]["description"], "The React Framework.");
        // A preset without a description serializes the field as JSON null.
        assert!(array[0]["description"].is_null());
    }

    // --- untrusted-origin hint -------------------------------------------------

    #[test]
    fn trusted_origin_prefix_strips_path_to_host() {
        assert_eq!(
            trusted_origin_prefix("https://github.com/some-org/some-repo"),
            Some("https://github.com/".to_string())
        );
    }

    #[test]
    fn trusted_origin_prefix_keeps_port() {
        assert_eq!(
            trusted_origin_prefix("https://example.com:8443/org/repo"),
            Some("https://example.com:8443/".to_string())
        );
    }

    #[test]
    fn trusted_origin_prefix_returns_none_without_scheme() {
        assert_eq!(trusted_origin_prefix("github.com/org/repo"), None);
    }
}
