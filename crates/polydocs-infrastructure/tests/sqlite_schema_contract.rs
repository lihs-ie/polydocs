use polydocs_infrastructure::dal::{
    connection::{install_sqlite_vec_auto_extension, open_connection},
    migrations::V001_INIT,
};
use rusqlite::{Connection, params};

struct TestDb {
    _dir: tempfile::TempDir,
    conn: Connection,
}

fn open_temp_db() -> TestDb {
    let dir = tempfile::tempdir().expect("tempdir");
    let conn = open_connection(&dir.path().join("polydocs.db")).expect("connection");
    TestDb { _dir: dir, conn }
}

fn object_exists(conn: &Connection, object_type: &str, name: &str) -> bool {
    conn.query_row(
        "SELECT EXISTS (
            SELECT 1 FROM sqlite_master
            WHERE type = ?1 AND name = ?2
        )",
        params![object_type, name],
        |row| row.get::<_, bool>(0),
    )
    .expect("object exists query")
}

fn fts_match_count(conn: &Connection, query: &str) -> i64 {
    conn.query_row(
        "SELECT count(*) FROM documents_fts WHERE documents_fts MATCH ?1",
        [query],
        |row| row.get(0),
    )
    .expect("fts count")
}

fn object_sql(conn: &Connection, name: &str) -> String {
    conn.query_row(
        "SELECT sql FROM sqlite_master WHERE name = ?1",
        [name],
        |row| row.get(0),
    )
    .expect("object sql")
}

fn indexed_columns(conn: &Connection, index: &str) -> Vec<String> {
    let mut statement = conn
        .prepare(&format!("PRAGMA index_info('{index}')"))
        .expect("index_info");
    statement
        .query_map([], |row| row.get::<_, String>(2))
        .expect("index rows")
        .collect::<rusqlite::Result<Vec<_>>>()
        .expect("index columns")
}

#[test]
fn migrations_create_current_schema_objects() {
    let db = open_temp_db();

    let version: i64 = db
        .conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .expect("user_version");
    assert_eq!(version, 8);

    for table in [
        "libraries",
        "documents",
        "documents_fts",
        "documents_vec",
        "blame_cache",
        "metrics_events",
    ] {
        assert!(object_exists(&db.conn, "table", table), "{table}");
    }
    assert!(!object_exists(&db.conn, "table", "_vec_health_check"));
    assert!(object_sql(&db.conn, "documents_fts").contains("USING fts5"));
    assert!(object_sql(&db.conn, "documents_vec").contains("USING vec0"));

    for table in ["libraries", "documents", "blame_cache", "metrics_events"] {
        let strict: i64 = db
            .conn
            .query_row(
                "SELECT strict FROM pragma_table_list WHERE name = ?1",
                [table],
                |row| row.get(0),
            )
            .expect("strict flag");
        assert_eq!(strict, 1, "{table}");
    }

    for index in [
        "idx_documents_library",
        "idx_documents_library_path",
        "idx_documents_library_staleness",
        "idx_libraries_last_synced_sha",
        "idx_metrics_events_timestamp",
        "idx_metrics_events_event_type",
    ] {
        assert!(object_exists(&db.conn, "index", index), "{index}");
    }
    assert_eq!(
        indexed_columns(&db.conn, "idx_documents_library"),
        ["library"]
    );
    assert_eq!(
        indexed_columns(&db.conn, "idx_documents_library_path"),
        ["library", "path"]
    );
    assert_eq!(
        indexed_columns(&db.conn, "idx_metrics_events_timestamp"),
        ["timestamp"]
    );
    assert_eq!(
        indexed_columns(&db.conn, "idx_metrics_events_event_type"),
        ["event_type", "timestamp"]
    );

    for trigger in [
        "documents_ai",
        "documents_au",
        "documents_ad",
        "documents_vec_ad",
    ] {
        assert!(object_exists(&db.conn, "trigger", trigger), "{trigger}");
    }
}

#[test]
fn cargo_dependency_pins_follow_sqlite_sot() {
    let crate_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let workspace_toml =
        std::fs::read_to_string(crate_dir.join("../../Cargo.toml")).expect("workspace Cargo.toml");
    let infrastructure_toml =
        std::fs::read_to_string(crate_dir.join("Cargo.toml")).expect("infrastructure Cargo.toml");

    assert!(
        workspace_toml
            .contains(r#"rusqlite       = { version = "0.39.0", features = ["bundled"] }"#)
    );
    assert!(workspace_toml.contains(r#"sqlite-vec     = "=0.1.9""#));
    assert!(infrastructure_toml.contains("rusqlite       = { workspace = true }"));
    assert!(infrastructure_toml.contains("sqlite-vec     = { workspace = true }"));
}

#[test]
fn v002_then_v003_upgrade_preserves_existing_metrics_rows() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("polydocs.db");
    {
        // Raw connection bypasses open_connection; register vec0 ourselves so
        // V001_INIT's documents_vec virtual table compiles under nextest isolation.
        install_sqlite_vec_auto_extension();
        let conn = Connection::open(&db_path).expect("v001 connection");
        conn.execute_batch(V001_INIT).expect("v001 schema");
        conn.pragma_update(None, "user_version", 1)
            .expect("v001 version");
        conn.execute(
            "INSERT INTO metrics_events (
                event_type,
                library,
                latency_ms,
                status,
                error_kind,
                detail,
                timestamp
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                "legacy",
                "nextjs",
                123_i64,
                "fallback",
                "fts5_syntax",
                r#"{"query":"Bun.serve"}"#,
                "2026-05-28T00:00:00Z"
            ],
        )
        .expect("legacy metrics row");
    }

    let conn = open_connection(&db_path).expect("upgraded connection");
    let row = conn
        .query_row(
            "SELECT event_type, library, latency_ms, status, error_kind, detail, timestamp
             FROM metrics_events
             WHERE id = 1",
            [],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                    row.get::<_, String>(6)?,
                ))
            },
        )
        .expect("preserved metrics row");

    assert_eq!(
        row,
        (
            "error".to_string(),
            "nextjs".to_string(),
            123,
            "fallback".to_string(),
            "fts5_syntax".to_string(),
            r#"{"query":"Bun.serve"}"#.to_string(),
            "2026-05-28T00:00:00Z".to_string(),
        )
    );
    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .expect("user_version");
    assert_eq!(version, 8);
}

#[test]
fn v003_upgrade_backfills_library_display_name() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("polydocs.db");
    {
        // Raw connection bypasses open_connection; register vec0 ourselves so
        // V001_INIT's documents_vec virtual table compiles under nextest isolation.
        install_sqlite_vec_auto_extension();
        let conn = Connection::open(&db_path).expect("v002 connection");
        conn.execute_batch(V001_INIT).expect("v001 schema");
        conn.execute_batch(
            polydocs_infrastructure::dal::migrations::V002_METRICS_EVENT_TYPE_EXPAND,
        )
        .expect("v002 schema");
        conn.pragma_update(None, "user_version", 2)
            .expect("v002 version");
        conn.execute(
            "INSERT INTO libraries (name, repo, base_url) VALUES (?1, ?2, ?3)",
            params![
                "nextjs",
                "https://github.com/vercel/next.js",
                "https://nextjs.org/docs"
            ],
        )
        .expect("legacy library row");
    }

    let conn = open_connection(&db_path).expect("upgraded connection");
    let display_name: String = conn
        .query_row(
            "SELECT display_name FROM libraries WHERE name = ?1",
            ["nextjs"],
            |row| row.get(0),
        )
        .expect("display_name");
    assert_eq!(display_name, "nextjs");
    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .expect("user_version");
    assert_eq!(version, 8);
}

#[test]
fn v006_adds_library_description_and_keywords_with_defaults() {
    // Findings #11/#19: the V006 forward migration must add a nullable
    // `description` column and a `keywords` JSON-array text column defaulting to
    // the empty array, without disturbing pre-existing library rows.
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("polydocs.db");
    {
        // Raw connection bypasses open_connection; register vec0 ourselves so
        // V001_INIT's documents_vec virtual table compiles under nextest isolation.
        install_sqlite_vec_auto_extension();
        let conn = Connection::open(&db_path).expect("v001 connection");
        conn.execute_batch(V001_INIT).expect("v001 schema");
        conn.execute_batch(
            polydocs_infrastructure::dal::migrations::V002_METRICS_EVENT_TYPE_EXPAND,
        )
        .expect("v002 schema");
        conn.execute_batch(polydocs_infrastructure::dal::migrations::V003_LIBRARY_DISPLAY_NAME)
            .expect("v003 schema");
        conn.pragma_update(None, "user_version", 3)
            .expect("v003 version");
        conn.execute(
            "INSERT INTO libraries (name, display_name, repo) VALUES (?1, ?2, ?3)",
            params!["nextjs", "Next.js", "https://github.com/vercel/next.js"],
        )
        .expect("legacy library row");
    }

    let conn = open_connection(&db_path).expect("upgraded connection");

    // The pre-existing row picks up NULL description and the '[]' default.
    let (description, keywords): (Option<String>, String) = conn
        .query_row(
            "SELECT description, keywords FROM libraries WHERE name = ?1",
            ["nextjs"],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .expect("description and keywords");
    assert_eq!(description, None);
    assert_eq!(keywords, "[]");

    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .expect("user_version");
    assert_eq!(version, 8);
}

#[test]
fn v007_upgrade_backfills_function_signatures_into_fts() {
    // Finding #4: the V007 forward migration rebuilds documents_fts with a
    // `function_signatures` column and must backfill it from documents that were
    // indexed under the old (signature-less) FTS schema, so a keyword search for
    // a signature-only identifier hits the chunk after upgrade.
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("polydocs.db");
    {
        // Raw connection bypasses open_connection; register vec0 ourselves so
        // V001_INIT's documents_vec virtual table compiles under nextest isolation.
        install_sqlite_vec_auto_extension();
        let conn = Connection::open(&db_path).expect("v001 connection");
        conn.execute_batch(V001_INIT).expect("v001 schema");
        conn.execute_batch(
            polydocs_infrastructure::dal::migrations::V002_METRICS_EVENT_TYPE_EXPAND,
        )
        .expect("v002 schema");
        conn.execute_batch(polydocs_infrastructure::dal::migrations::V003_LIBRARY_DISPLAY_NAME)
            .expect("v003 schema");
        conn.execute_batch(
            polydocs_infrastructure::dal::migrations::V004_DOCUMENTS_VEC_DELETE_TRIGGER,
        )
        .expect("v004 schema");
        conn.execute_batch(
            polydocs_infrastructure::dal::migrations::V005_DOCUMENTS_LIBRARY_PATH_INDEX,
        )
        .expect("v005 schema");
        conn.execute_batch(
            polydocs_infrastructure::dal::migrations::V006_LIBRARY_DESCRIPTION_KEYWORDS,
        )
        .expect("v006 schema");
        conn.pragma_update(None, "user_version", 6)
            .expect("v006 version");
        conn.execute(
            "INSERT INTO libraries (name, display_name, repo) VALUES (?1, ?2, ?3)",
            params!["nextjs", "Next.js", "https://github.com/vercel/next.js"],
        )
        .expect("legacy library row");
        // The prose deliberately omits the identifier `spawn_blocking`; it lives
        // only in the JSON-encoded function_signatures column.
        conn.execute(
            "INSERT INTO documents (
                library, path, chunk_index, title, content, last_updated, function_signatures
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                "nextjs",
                "docs/concurrency.md",
                0,
                "Concurrency",
                "Run heavy work off the async executor.",
                "2026-05-28T00:00:00Z",
                r#"["fn spawn_blocking(work: F) -> JoinHandle<R>"]"#,
            ],
        )
        .expect("legacy document row");
    }

    let conn = open_connection(&db_path).expect("upgraded connection");

    // Pre-existing prose still matches.
    let prose_hits: i64 = conn
        .query_row(
            "SELECT count(*) FROM documents_fts WHERE documents_fts MATCH 'executor'",
            [],
            |row| row.get(0),
        )
        .expect("prose match");
    assert_eq!(prose_hits, 1);

    // The backfilled signature identifier is now searchable.
    let signature_hits: i64 = conn
        .query_row(
            "SELECT count(*) FROM documents_fts WHERE documents_fts MATCH 'spawn_blocking'",
            [],
            |row| row.get(0),
        )
        .expect("signature match");
    assert_eq!(signature_hits, 1);

    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .expect("user_version");
    assert_eq!(version, 8);
}

#[test]
fn schema_constraints_reject_duplicate_documents_and_blame_cache_rows() {
    let db = open_temp_db();
    db.conn
        .execute(
            "INSERT INTO libraries (name, display_name, repo) VALUES (?1, ?2, ?3)",
            params!["nextjs", "Next.js", "https://github.com/vercel/next.js"],
        )
        .expect("library");
    db.conn
        .execute(
            "INSERT INTO documents (library, path, chunk_index, title, content, last_updated)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                "nextjs",
                "docs/routing.md",
                0,
                "Routing",
                "App Router content",
                "2026-05-28T00:00:00Z"
            ],
        )
        .expect("document");

    let duplicate_document = db.conn.execute(
        "INSERT INTO documents (library, path, chunk_index, title, content, last_updated)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            "nextjs",
            "docs/routing.md",
            0,
            "Routing",
            "Duplicate content",
            "2026-05-28T00:00:00Z"
        ],
    );
    assert!(duplicate_document.is_err());

    db.conn
        .execute(
            "INSERT INTO blame_cache (library, file_path, commit_sha, blame_json)
             VALUES (?1, ?2, ?3, ?4)",
            params!["nextjs", "docs/routing.md", "abcdef0", "{}"],
        )
        .expect("blame cache");
    let duplicate_blame = db.conn.execute(
        "INSERT INTO blame_cache (library, file_path, commit_sha, blame_json)
         VALUES (?1, ?2, ?3, ?4)",
        params!["nextjs", "docs/routing.md", "abcdef0", "{}"],
    );
    assert!(duplicate_blame.is_err());
}

#[test]
fn fts_triggers_sync_insert_update_delete() {
    let db = open_temp_db();
    db.conn
        .execute(
            "INSERT INTO libraries (name, display_name, repo) VALUES (?1, ?2, ?3)",
            params!["nextjs", "Next.js", "https://github.com/vercel/next.js"],
        )
        .expect("library");
    db.conn
        .execute(
            "INSERT INTO documents (library, path, chunk_index, title, content, last_updated)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                "nextjs",
                "docs/routing.md",
                0,
                "Routing",
                "App Router content",
                "2026-05-28T00:00:00Z"
            ],
        )
        .expect("document");
    assert_eq!(fts_match_count(&db.conn, "Router"), 1);

    db.conn
        .execute(
            "UPDATE documents SET content = ?1 WHERE library = ?2 AND path = ?3",
            params!["Updated cache guide", "nextjs", "docs/routing.md"],
        )
        .expect("update");
    assert_eq!(fts_match_count(&db.conn, "Router"), 0);
    assert_eq!(fts_match_count(&db.conn, "Updated"), 1);

    db.conn
        .execute("DELETE FROM documents WHERE library = ?1", ["nextjs"])
        .expect("delete");
    assert_eq!(fts_match_count(&db.conn, "Updated"), 0);
}

#[test]
fn libraries_display_name_rejects_empty_values() {
    let db = open_temp_db();

    let omitted_display_name = db.conn.execute(
        "INSERT INTO libraries (name, repo) VALUES (?1, ?2)",
        params!["nextjs", "https://github.com/vercel/next.js"],
    );
    assert!(omitted_display_name.is_err());

    db.conn
        .execute(
            "INSERT INTO libraries (name, display_name, repo) VALUES (?1, ?2, ?3)",
            params!["nextjs", "Next.js", "https://github.com/vercel/next.js"],
        )
        .expect("library");

    let empty_update = db.conn.execute(
        "UPDATE libraries SET display_name = ?1 WHERE name = ?2",
        params!["", "nextjs"],
    );
    assert!(empty_update.is_err());
}

#[test]
fn metrics_events_accepts_v002_event_types_and_rejects_unknown_values() {
    let db = open_temp_db();

    for event_type in ["search", "index", "sync", "error", "auth", "trust"] {
        db.conn
            .execute(
                "INSERT INTO metrics_events (event_type) VALUES (?1)",
                [event_type],
            )
            .expect("valid event_type");
    }

    let invalid = db.conn.execute(
        "INSERT INTO metrics_events (event_type) VALUES (?1)",
        ["other"],
    );
    assert!(invalid.is_err());

    db.conn
        .execute(
            "INSERT INTO metrics_events (event_type, library) VALUES (?1, ?2)",
            params!["search", "deleted-library"],
        )
        .expect("metrics does not require library FK");
}
