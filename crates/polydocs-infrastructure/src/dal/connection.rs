use std::{
    env,
    ffi::{c_char, c_int},
    fs, io,
    path::{Path, PathBuf},
    sync::Once,
};

use rusqlite::{Connection, OpenFlags};
use rusqlite_migration::{M, Migrations};

use crate::dal::migrations::{
    V001_INIT, V002_METRICS_EVENT_TYPE_EXPAND, V003_LIBRARY_DISPLAY_NAME,
    V004_DOCUMENTS_VEC_DELETE_TRIGGER, V005_DOCUMENTS_LIBRARY_PATH_INDEX,
    V006_LIBRARY_DESCRIPTION_KEYWORDS, V007_DOCUMENTS_FTS_FUNCTION_SIGNATURES,
    V008_LIBRARY_STALENESS, V009_CHUNK_LANGUAGE_PRESERVE,
};

#[derive(Debug, thiserror::Error)]
pub enum DatabaseError {
    #[error("home directory is not available")]
    HomeDirectoryUnavailable,
    #[error("failed to create database directory: {0}")]
    CreateDirectory(#[from] io::Error),
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("migration error: {0}")]
    Migration(#[from] rusqlite_migration::Error),
}

pub type Result<T> = std::result::Result<T, DatabaseError>;

pub fn resolve_database_path() -> Result<PathBuf> {
    resolve_database_path_with(
        |key| env::var_os(key).map(PathBuf::from),
        home_dir().ok_or(DatabaseError::HomeDirectoryUnavailable)?,
    )
}

fn resolve_database_path_with<F>(mut env_path: F, home: PathBuf) -> Result<PathBuf>
where
    F: FnMut(&str) -> Option<PathBuf>,
{
    if let Some(path) = env_path("POLYDOCS_DB_PATH") {
        return Ok(path);
    }

    if let Some(data_home) = env_path("XDG_DATA_HOME") {
        return Ok(data_home.join("polydocs").join("polydocs.db"));
    }

    Ok(home
        .join(".local")
        .join("share")
        .join("polydocs")
        .join("polydocs.db"))
}

fn home_dir() -> Option<PathBuf> {
    env::var_os("HOME").map(PathBuf::from)
}

pub fn open_default_connection() -> Result<Connection> {
    let path = resolve_database_path()?;
    open_connection(&path)
}

pub fn open_connection(db_path: &Path) -> Result<Connection> {
    ensure_parent_dir(db_path)?;
    install_sqlite_vec_auto_extension();

    let mut conn = Connection::open_with_flags(
        db_path,
        OpenFlags::SQLITE_OPEN_CREATE | OpenFlags::SQLITE_OPEN_READ_WRITE,
    )?;
    configure_pragmas(&conn)?;
    verify_sqlite_vec(&conn)?;
    run_migrations(&mut conn)?;
    Ok(conn)
}

fn ensure_parent_dir(db_path: &Path) -> Result<()> {
    if let Some(parent) = db_path.parent() {
        fs::create_dir_all(parent)?;
    }
    Ok(())
}

/// Registers the bundled `sqlite-vec` (`vec0`) extension as a SQLite
/// auto-extension for the whole process.
///
/// Idempotent (guarded by [`Once`]). `open_connection` calls this, so normal
/// production code never needs to. It is `pub` so that tests which open a RAW
/// [`Connection`] (bypassing `open_connection`) to exercise migration SQL in
/// isolation can register `vec0` first — under `cargo nextest` each test runs
/// in its own process, so a test cannot rely on another test having registered
/// the extension. Without this, `V001_INIT` (which creates the `documents_vec`
/// `vec0` virtual table) fails with `no such module: vec0`.
pub fn install_sqlite_vec_auto_extension() {
    static INSTALL: Once = Once::new();
    INSTALL.call_once(|| unsafe {
        type SqliteAutoExtension = unsafe extern "C" fn(
            *mut rusqlite::ffi::sqlite3,
            *mut *mut c_char,
            *const rusqlite::ffi::sqlite3_api_routines,
        ) -> c_int;
        rusqlite::ffi::sqlite3_auto_extension(Some(std::mem::transmute::<
            *const (),
            SqliteAutoExtension,
        >(
            sqlite_vec::sqlite3_vec_init as *const ()
        )));
    });
}

fn configure_pragmas(conn: &Connection) -> rusqlite::Result<()> {
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    conn.pragma_update(None, "busy_timeout", 5000)?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    conn.pragma_update(None, "cache_size", -8000i64)?;
    conn.pragma_update(None, "temp_store", "MEMORY")?;
    conn.pragma_update(None, "mmap_size", 268_435_456i64)?;
    Ok(())
}

fn verify_sqlite_vec(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE VIRTUAL TABLE temp._vec_health_check USING vec0(val FLOAT[1]);
         DROP TABLE temp._vec_health_check;",
    )
}

fn run_migrations(conn: &mut Connection) -> std::result::Result<(), rusqlite_migration::Error> {
    Migrations::new(vec![
        M::up(V001_INIT),
        M::up(V002_METRICS_EVENT_TYPE_EXPAND),
        M::up(V003_LIBRARY_DISPLAY_NAME),
        M::up(V004_DOCUMENTS_VEC_DELETE_TRIGGER),
        M::up(V005_DOCUMENTS_LIBRARY_PATH_INDEX),
        M::up(V006_LIBRARY_DESCRIPTION_KEYWORDS),
        M::up(V007_DOCUMENTS_FTS_FUNCTION_SIGNATURES),
        M::up(V008_LIBRARY_STALENESS),
        M::up(V009_CHUNK_LANGUAGE_PRESERVE),
    ])
    .to_latest(conn)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::params;

    #[test]
    fn resolves_database_path_by_polydocs_then_xdg_then_home() {
        let home = PathBuf::from("/home/tester");
        let explicit = resolve_database_path_with(
            |key| match key {
                "POLYDOCS_DB_PATH" => Some(PathBuf::from("/tmp/polydocs/custom.db")),
                "XDG_DATA_HOME" => Some(PathBuf::from("/tmp/xdg")),
                _ => None,
            },
            home.clone(),
        )
        .expect("path");
        assert_eq!(explicit, PathBuf::from("/tmp/polydocs/custom.db"));

        let xdg = resolve_database_path_with(
            |key| match key {
                "XDG_DATA_HOME" => Some(PathBuf::from("/tmp/xdg")),
                _ => None,
            },
            home.clone(),
        )
        .expect("path");
        assert_eq!(xdg, PathBuf::from("/tmp/xdg/polydocs/polydocs.db"));

        let fallback = resolve_database_path_with(|_| None, home).expect("path");
        assert_eq!(
            fallback,
            PathBuf::from("/home/tester/.local/share/polydocs/polydocs.db")
        );
    }

    #[test]
    fn opens_database_with_pragmas_and_current_schema() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join("nested").join("polydocs.db");
        let conn = open_connection(&db_path).expect("connection");

        assert!(db_path.exists());
        let journal_mode: String = conn
            .query_row("PRAGMA journal_mode", [], |row| row.get(0))
            .expect("journal mode");
        assert_eq!(journal_mode.to_ascii_lowercase(), "wal");

        let synchronous: i64 = conn
            .query_row("PRAGMA synchronous", [], |row| row.get(0))
            .expect("synchronous");
        assert_eq!(synchronous, 1);

        let foreign_keys: i64 = conn
            .query_row("PRAGMA foreign_keys", [], |row| row.get(0))
            .expect("foreign_keys");
        assert_eq!(foreign_keys, 1);

        let busy_timeout: i64 = conn
            .query_row("PRAGMA busy_timeout", [], |row| row.get(0))
            .expect("busy_timeout");
        assert_eq!(busy_timeout, 5000);

        let version: i64 = conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .expect("user_version");
        assert_eq!(version, 9);

        for table in [
            "libraries",
            "documents",
            "documents_fts",
            "documents_vec",
            "blame_cache",
            "metrics_events",
        ] {
            let count: i64 = conn
                .query_row(
                    "SELECT count(*) FROM sqlite_master WHERE name = ?1",
                    [table],
                    |row| row.get(0),
                )
                .expect("table exists");
            assert_eq!(count, 1, "{table}");
        }
    }

    #[test]
    fn cache_size_temp_store_mmap_size_pragmas_are_set() {
        let dir = tempfile::tempdir().expect("tempdir");
        let conn = open_connection(&dir.path().join("polydocs.db")).expect("connection");

        let cache_size: i64 = conn
            .query_row("PRAGMA cache_size", [], |row| row.get(0))
            .expect("cache_size");
        assert_eq!(cache_size, -8000);

        let temp_store: i64 = conn
            .query_row("PRAGMA temp_store", [], |row| row.get(0))
            .expect("temp_store");
        // 2 = MEMORY
        assert_eq!(temp_store, 2);

        let mmap_size: i64 = conn
            .query_row("PRAGMA mmap_size", [], |row| row.get(0))
            .expect("mmap_size");
        assert_eq!(mmap_size, 268_435_456);
    }

    #[test]
    fn document_triggers_keep_fts_in_sync_and_fk_cascades() {
        let dir = tempfile::tempdir().expect("tempdir");
        let conn = open_connection(&dir.path().join("polydocs.db")).expect("connection");

        conn.execute(
            "INSERT INTO libraries (name, display_name, repo) VALUES (?1, ?2, ?3)",
            params!["nextjs", "Next.js", "https://github.com/vercel/next.js"],
        )
        .expect("library");
        conn.execute(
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

        let fts_count: i64 = conn
            .query_row(
                "SELECT count(*) FROM documents_fts WHERE documents_fts MATCH 'Router'",
                [],
                |row| row.get(0),
            )
            .expect("fts count");
        assert_eq!(fts_count, 1);

        conn.execute("DELETE FROM libraries WHERE name = ?1", ["nextjs"])
            .expect("cascade");
        let document_count: i64 = conn
            .query_row("SELECT count(*) FROM documents", [], |row| row.get(0))
            .expect("documents count");
        assert_eq!(document_count, 0);
    }
}
