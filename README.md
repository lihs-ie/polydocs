# polydocs

**Local-first docs context provider for AI coding agents.**

polydocs fetches library documentation from GitHub via sparse checkout, indexes it into a local SQLite database (FTS5 full-text + vector embeddings), and exposes it to your editor through an MCP stdio server. No external service, no API key, no data leaving your machine.

Designed for [Claude Code](https://docs.anthropic.com/en/docs/claude-code), [Cursor](https://cursor.com), [Cline](https://github.com/cline/cline), and [Codex](https://github.com/openai/openai-codex).

---

## Why polydocs?

- **Offline-capable** — indexed docs live in a local SQLite file; search works without a network connection
- **Staleness-aware** — every search result carries `staleness_band` (fresh / recent / stale / outdated) derived from `git blame`, so your agent knows when content is out of date
- **Hybrid search** — FTS5 BM25 keyword ranking + all-MiniLM-L6-v2 vector embeddings combined via Reciprocal Rank Fusion (RRF)
- **Preset library** — one-command indexing for popular libraries (`nextjs`, `react`, `tokio`, `serde`, `axum`, ...)
- **No runtime dependency** — prebuilt binaries ship via Homebrew tap and GitHub Releases; Rust toolchain not required for end users

---

## Quick start (5 steps)

These 5 steps take you from a fresh machine to your first AI-assisted search:

```
Step 1  Install polydocs
Step 2  polydocs add <library>
Step 3  polydocs setup --editor <editor>
Step 4  Restart your editor
Step 5  Ask your AI agent about <library>
```

### Step 1 — Install

**Homebrew (macOS / Linux, recommended)**

```sh
brew install lihs-ie/polydocs/polydocs
```

**Prebuilt binary (all platforms)**

Download the binary for your platform from the [GitHub Releases page](https://github.com/lihs-ie/polydocs/releases) and place it somewhere on your `$PATH`.

| Platform | Binary |
|---|---|
| macOS arm64 (Apple Silicon) | `polydocs-aarch64-apple-darwin` |
| macOS x86_64 | `polydocs-x86_64-apple-darwin` |
| Linux x86_64 | `polydocs-x86_64-unknown-linux-gnu` |
| Linux arm64 | `polydocs-aarch64-unknown-linux-gnu` |
| Windows x86_64 | `polydocs-x86_64-pc-windows-msvc.exe` |

**cargo install (developers)**

```sh
cargo install polydocs
```

Requires Rust 1.88+.

---

### Step 2 — Index a library

```sh
# Use a preset (recommended)
polydocs add nextjs --preset nextjs

# Or specify a GitHub repository manually
polydocs add mylib \
  --repo https://github.com/org/mylib \
  --docs-path docs/ \
  --base-url https://mylib.dev/docs
```

Available presets: `nextjs`, `react`, `tokio`, `serde`, `axum` (see [Preset System](#preset-system) below).

---

### Step 3 — Configure your editor

```sh
polydocs setup --editor claude-code   # Claude Code
polydocs setup --editor cursor        # Cursor
polydocs setup --editor cline         # Cline
polydocs setup --editor codex         # Codex
```

This writes the MCP server entry to your editor's configuration file automatically. Preview changes without writing with `--dry-run`.

---

### Step 4 — Restart your editor

Restart the editor so it picks up the new MCP server configuration.

---

### Step 5 — Search

In Claude Code:
```
search for Next.js App Router streaming RSC
```

Or call the MCP tool directly from any MCP-compatible client:
```json
{
  "method": "tools/call",
  "params": {
    "name": "search",
    "arguments": {
      "query": "App Router streaming RSC",
      "library": "nextjs",
      "limit": 5
    }
  }
}
```

---

## MCP configuration

`polydocs setup --editor <editor>` handles this automatically. The sections below document the resulting configuration for reference or manual setup.

### Claude Code

`polydocs setup --editor claude-code` writes to `.claude/settings.json` in your project (or global `~/.claude/settings.json`):

```json
{
  "mcpServers": {
    "polydocs": {
      "command": "polydocs",
      "args": ["serve"]
    }
  }
}
```

### Cursor

`polydocs setup --editor cursor` writes to `.cursor/mcp.json`:

```json
{
  "mcpServers": {
    "polydocs": {
      "command": "polydocs",
      "args": ["serve"]
    }
  }
}
```

### Cline

`polydocs setup --editor cline` writes the MCP server entry to Cline's VS Code extension settings (`cline_mcp_settings.json`):

```json
{
  "mcpServers": {
    "polydocs": {
      "command": "polydocs",
      "args": ["serve"],
      "disabled": false
    }
  }
}
```

### Codex

`polydocs setup --editor codex` writes to `~/.codex/config.json`:

```json
{
  "mcpServers": {
    "polydocs": {
      "command": "polydocs",
      "args": ["serve"]
    }
  }
}
```

---

## MCP tools

The MCP server exposes 3 stable tools over stdio JSON-RPC (MCP protocol version `2025-11-25`).

### `search`

Hybrid FTS5 BM25 + vector embedding search across indexed documentation.

| Parameter | Type | Required | Default | Description |
|---|---|---|---|---|
| `query` | string | yes | — | Natural language query (max 512 chars) |
| `library` | string | no | — | Restrict to a specific library |
| `limit` | integer | no | 10 | Number of results (max 20) |
| `mode` | string | no | `hybrid` | `keyword` / `semantic` / `hybrid` |

Each result includes: `library`, `path`, `title`, `content`, `url`, `last_updated`, `age_days`, `staleness_band`, `is_latest`, `commits_behind`, `score`.

`staleness_band` values: `fresh` (<30 days), `recent` (30–180 days), `stale` (180–365 days), `outdated` (>365 days).

### `read`

Retrieve the full content of a specific document.

| Parameter | Type | Required | Description |
|---|---|---|---|
| `doc_id` | integer | one of | `documents.id` — takes precedence over `library` + `path` |
| `library` | string | one of | Library name |
| `path` | string | one of | Document relative path |
| `chunk_index` | integer | no | Return a specific chunk only; omit to return all chunks joined |

### `list_libraries`

List all indexed libraries with freshness summary. No parameters required.

Returns: `name`, `version`, `last_indexed`, `total_chunks`, `oldest_age_days`, `commits_behind`, `staleness_band` for each library.

---

## CLI reference

### Global flags

| Flag | Default | Description |
|---|---|---|
| `--config <PATH>` | `$XDG_CONFIG_HOME/polydocs/config.toml` | Config file path |
| `--db <PATH>` | `$XDG_DATA_HOME/polydocs/index.db` | SQLite database path |
| `--log-level <LEVEL>` | `warn` | `trace` / `debug` / `info` / `warn` / `error` |
| `--json` | false | Force JSON output |

### `polydocs add <library>`

Index a library from a GitHub repository.

```sh
# Preset mode
polydocs add nextjs --preset nextjs

# Manual mode
polydocs add fastapi \
  --repo https://github.com/fastapi/fastapi \
  --branch main \
  --docs-path docs/en \
  --base-url https://fastapi.tiangolo.com \
  --extensions md,rst

# Skip embedding (FTS5 keyword-only)
polydocs add mylib --preset mylib --no-embed
```

| Flag | Description |
|---|---|
| `--preset <NAME>` | Use a preset; omit for manual mode |
| `--repo <URL>` | Git repository URL (required in manual mode) |
| `--branch <BRANCH>` | Branch to check out (default: `main`) |
| `--docs-path <PATH>` | Sparse-checkout path (default: `docs/`) |
| `--base-url <URL>` | Public documentation URL prefix |
| `--extensions <EXTS>` | File extensions, comma-separated (default: `md,mdx`) |
| `--no-embed` | Skip vector embedding; use FTS5 only |

### `polydocs remove <library>`

Remove a library and its index from the database.

```sh
polydocs remove nextjs
polydocs remove nextjs --force   # skip confirmation prompt
```

### `polydocs list`

Show all indexed libraries with staleness information.

```sh
polydocs list
polydocs list --format json
polydocs list --format prometheus
```

Example output:

```
NAME       VERSION  CHUNKS  LAST_INDEXED          COMMITS_BEHIND  STALENESS
nextjs     15.2     4230    2026-05-24T10:00:00Z  0               fresh
fastapi    0.115    1840    2026-05-20T08:00:00Z  3               recent
```

### `polydocs search <query>`

Run a hybrid search from the command line.

```sh
polydocs search "App Router data fetching"
polydocs search "dependency injection" --library axum --limit 10
polydocs search "stream" --mode semantic --format json
```

| Flag | Description |
|---|---|
| `--library <NAME>` | Restrict search to one library |
| `--limit <N>` | Number of results (default 5, max 20) |
| `--mode <MODE>` | `keyword` / `semantic` / `hybrid` (default: `hybrid`) |
| `--format <FMT>` | `text` / `json` (default: `text`) |

### `polydocs sync [library]`

Fetch upstream changes and re-index modified documents.

```sh
polydocs sync              # sync all libraries
polydocs sync nextjs       # sync one library
polydocs sync --force      # force full rebuild
polydocs sync --no-embed   # re-index without updating embeddings
```

> `--experimental-schedule <CRON>` starts a daemon using crontab syntax. This flag is **experimental** and may change without a major version bump.

### `polydocs setup --editor <editor>`

Write the MCP server entry to your editor's configuration file.

```sh
polydocs setup --editor claude-code   # Claude Code
polydocs setup --editor cursor        # Cursor
polydocs setup --editor cline         # Cline
polydocs setup --editor codex         # Codex
polydocs setup --editor claude-code --dry-run   # preview without writing
```

### `polydocs serve`

Start the MCP stdio server. Normally called by the editor automatically; you rarely need to run this directly.

```sh
polydocs serve
```

### `polydocs auth`

Manage your GitHub token (required for private repositories and high-volume preset validation).

```sh
polydocs auth login    # store token in OS keychain interactively
polydocs auth logout   # remove token from OS keychain
polydocs auth status   # check token existence and expiry
```

### `polydocs trust`

Manage the origin allowlist. Only hosts in the allowlist can be used as `--repo` targets.

```sh
polydocs trust list
polydocs trust add https://github.com/myorg
polydocs trust remove https://github.com/myorg
```

### `polydocs metrics`

Display search and index statistics.

```sh
polydocs metrics              # JSON output (default)
polydocs metrics --format prometheus
```

### `polydocs preset-validate`

Validate preset YAML files against the registry schema.

```sh
polydocs preset-validate          # validate all presets
polydocs preset-validate nextjs   # validate one preset
polydocs preset-validate --all
```

### `polydocs eval [library]`

Run the retrieval quality benchmark against the golden question set.

```sh
polydocs eval
polydocs eval nextjs
polydocs eval --questions tests/fixtures/eval/questions.yaml --format json
polydocs eval --grid-search   # tune RRF α/β/k parameters
```

Target: top-1 hit rate ≥ 0.95, p95 latency ≤ 200ms.

---

## Preset system

Presets are YAML files that define how to index a popular library. The bundled presets live in [`presets/`](./presets/).

```yaml
# presets/nextjs.yaml
identifier: nextjs
name: "Next.js"
repo: "https://github.com/vercel/next.js"
branch: "canary"
docs_path: "docs"
base_url: "https://nextjs.org/docs"
extensions:
  - md
  - mdx
```

**Bundled presets**

| Preset | Library | Docs branch |
|---|---|---|
| `nextjs` | Next.js | canary |
| `react` | React | main |
| `tokio` | Tokio | master |
| `serde` | Serde | master |
| `axum` | Axum | main |

Validate all bundled presets:

```sh
polydocs preset-validate --all
```

---

## Architecture overview

```
polydocs-presentation  (CLI + MCP server)
    └─ polydocs-use-case  (application logic)
         └─ polydocs-domain  (entities, traits, pure logic)
              └─ polydocs-infrastructure  (SQLite, git2, embeddings, parsers)
```

- **Search**: FTS5 BM25 + all-MiniLM-L6-v2 (384-dim) combined with Reciprocal Rank Fusion
- **Storage**: SQLite with FTS5 and sqlite-vec (`=0.1.9`)
- **Parsers**: Markdown, MDX, reStructuredText, AsciiDoc, Literate Haskell
- **MCP**: [rmcp](https://crates.io/crates/rmcp) 1.7.0, stdio transport, protocol version `2025-11-25`

---

## Version information

```sh
polydocs --version
# polydocs 1.0.0 (commit: a1b89eb, rmcp: 1.7.0, schema_version: 1)
```

polydocs follows [Semantic Versioning 2.0.0](https://semver.org/). The 3 MCP tools (`search`, `read`, `list_libraries`) are stable in v1.x. Flags prefixed `--experimental-*` may change in MINOR releases.

---

## man page

The `polydocs.1.gz` man page is included in every [GitHub Release](https://github.com/lihs-ie/polydocs/releases). Install it manually:

```sh
# macOS / Linux
gunzip polydocs.1.gz
sudo mv polydocs.1 /usr/local/share/man/man1/
man polydocs
```

---

## Contributing

Issues and pull requests are welcome. See [AGENTS.md](./AGENTS.md) for the AI agent development workflow, and the [`docs/`](./docs/) directory for requirements, system design, and API specifications.

---

## License

MIT OR Apache-2.0. See [LICENSE](./LICENSE).
