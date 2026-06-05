use std::{collections::HashMap, sync::Arc};

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use polydocs_domain::{
    BaseUrl, BlameEntry, BlameLineInfo, ChunkContent, CommitSha, DocStore, DocStoreError, DocsPath,
    Document, DocumentIdentifier, FunctionSignature, Library, LibraryIdentifier, LibraryName,
    MetricsSummary, StalenessThresholds, Title, Url,
};
use rusqlite::{Connection, OptionalExtension, params, params_from_iter, types::Value};
use serde::{Deserialize, Serialize};
use tokio::sync::{Mutex, MutexGuard};

use super::transaction_gate::transaction_gate;

#[derive(Clone)]
pub struct SqliteDocStore {
    connection: Arc<Mutex<Connection>>,
    transaction_gate: Arc<Mutex<()>>,
    bypass_transaction_gate: bool,
}

impl SqliteDocStore {
    pub fn new(connection: Arc<Mutex<Connection>>) -> Self {
        let transaction_gate = transaction_gate(&connection);
        Self {
            connection,
            transaction_gate,
            bypass_transaction_gate: false,
        }
    }

    pub fn connection(&self) -> Arc<Mutex<Connection>> {
        self.connection.clone()
    }

    pub(super) fn for_unit_of_work(
        connection: Arc<Mutex<Connection>>,
        transaction_gate: Arc<Mutex<()>>,
    ) -> Self {
        Self {
            connection,
            transaction_gate,
            bypass_transaction_gate: true,
        }
    }

    async fn transaction_guard(&self) -> Option<MutexGuard<'_, ()>> {
        if self.bypass_transaction_gate {
            None
        } else {
            Some(self.transaction_gate.lock().await)
        }
    }
}

#[async_trait]
impl DocStore for SqliteDocStore {
    async fn upsert_document(
        &self,
        document: &Document,
    ) -> Result<DocumentIdentifier, DocStoreError> {
        let _transaction_guard = self.transaction_guard().await;
        let conn = self.connection.lock().await;
        let signatures = encode_function_signatures(&document.function_signatures)?;
        let identifier = conn
            .query_row(
                "INSERT INTO documents (
                    library, path, chunk_index, title, content, url, line_start, line_end,
                    last_updated, function_signatures, language, is_code
                 )
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
                 ON CONFLICT(library, path, chunk_index) DO UPDATE SET
                    title = excluded.title,
                    content = excluded.content,
                    url = excluded.url,
                    line_start = excluded.line_start,
                    line_end = excluded.line_end,
                    last_updated = excluded.last_updated,
                    function_signatures = excluded.function_signatures,
                    language = excluded.language,
                    is_code = excluded.is_code
                 RETURNING id",
                params![
                    document.library.as_str(),
                    document.path.as_str(),
                    i64::from(document.chunk_index),
                    document.title.as_str(),
                    document.content.as_str(),
                    document.url.as_str(),
                    i64::from(document.line_start),
                    i64::from(document.line_end),
                    document.last_updated.to_rfc3339(),
                    signatures,
                    document.language.as_deref(),
                    i64::from(document.is_code),
                ],
                |row| row.get::<_, i64>(0),
            )
            .map_err(|err| map_sqlite_error(err, None))?;
        conn.execute("DELETE FROM documents_vec WHERE doc_id = ?1", [identifier])
            .map_err(|err| map_sqlite_error(err, None))?;
        Ok(DocumentIdentifier::from(identifier))
    }

    async fn fts5_search<'a>(
        &self,
        query: &str,
        library: Option<&'a LibraryIdentifier>,
        limit: usize,
    ) -> Result<Vec<(DocumentIdentifier, f64)>, DocStoreError> {
        if limit == 0 {
            return Ok(vec![]);
        }

        // Sanitize the user query for FTS5: split on whitespace and wrap each
        // token in double-quotes. FTS5 then treats every token as a literal
        // phrase joined by implicit AND, which (a) stops metacharacters
        // (`.`, `:`, `*`, `OR`, `AND`, parentheses, etc.) from raising parse
        // errors on ordinary user-facing search strings, while (b) preserving
        // multi-term AND semantics and BM25 ranking instead of collapsing the
        // whole query into one rigid phrase. Tokens with no alphanumeric
        // content (e.g. a bare ":>") are dropped so a symbol-only query
        // degrades to an empty result set rather than an FTS5 syntax error.
        let sanitized_query = query
            .split_whitespace()
            .filter_map(|token| {
                let cleaned = token.replace('"', "");
                if cleaned.chars().any(|character| character.is_alphanumeric()) {
                    Some(format!("\"{cleaned}\""))
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
            .join(" ");
        if sanitized_query.is_empty() {
            return Ok(vec![]);
        }

        let _transaction_guard = self.transaction_guard().await;
        let conn = self.connection.lock().await;
        let mut results = Vec::new();
        match library {
            Some(library) => {
                let mut statement = conn
                    .prepare(
                        "SELECT rowid, rank
                         FROM documents_fts
                         WHERE documents_fts MATCH ?1
                           AND rowid IN (SELECT id FROM documents WHERE library = ?2)
                         ORDER BY rank
                         LIMIT ?3",
                    )
                    .map_err(|err| map_sqlite_error(err, Some(query)))?;
                let rows = statement
                    .query_map(
                        params![sanitized_query, library.as_str(), limit as i64],
                        |row| Ok((row.get::<_, i64>(0)?, row.get::<_, f64>(1)?)),
                    )
                    .map_err(|err| map_sqlite_error(err, Some(query)))?;
                for row in rows {
                    let (identifier, score) =
                        row.map_err(|err| map_sqlite_error(err, Some(query)))?;
                    results.push((DocumentIdentifier::from(identifier), score));
                }
            }
            None => {
                let mut statement = conn
                    .prepare(
                        "SELECT rowid, rank
                         FROM documents_fts
                         WHERE documents_fts MATCH ?1
                         ORDER BY rank
                         LIMIT ?2",
                    )
                    .map_err(|err| map_sqlite_error(err, Some(query)))?;
                let rows = statement
                    .query_map(params![sanitized_query, limit as i64], |row| {
                        Ok((row.get::<_, i64>(0)?, row.get::<_, f64>(1)?))
                    })
                    .map_err(|err| map_sqlite_error(err, Some(query)))?;
                for row in rows {
                    let (identifier, score) =
                        row.map_err(|err| map_sqlite_error(err, Some(query)))?;
                    results.push((DocumentIdentifier::from(identifier), score));
                }
            }
        }
        Ok(results)
    }

    async fn fetch_documents(
        &self,
        documents: &[DocumentIdentifier],
    ) -> Result<Vec<Document>, DocStoreError> {
        if documents.is_empty() {
            return Ok(vec![]);
        }

        let values = documents
            .iter()
            .enumerate()
            .map(|(index, _)| format!("({index}, ?{})", index + 1))
            .collect::<Vec<_>>()
            .join(", ");
        let sql = format!(
            "WITH requested(ord, id) AS (VALUES {values})
             SELECT
                d.id, d.library, d.path, d.chunk_index, d.title, d.content, d.url,
                d.line_start, d.line_end, d.last_updated, d.function_signatures,
                d.language, d.is_code
             FROM requested r
             JOIN documents d ON d.id = r.id
             ORDER BY r.ord"
        );
        let params = documents
            .iter()
            .map(|identifier| Value::Integer(identifier.as_i64()))
            .collect::<Vec<_>>();
        let _transaction_guard = self.transaction_guard().await;
        let conn = self.connection.lock().await;
        let mut statement = conn
            .prepare(&sql)
            .map_err(|err| map_sqlite_error(err, None))?;
        let rows = statement
            .query_map(params_from_iter(params.iter()), document_from_row)
            .map_err(|err| map_sqlite_error(err, None))?;
        let fetched = rows
            .collect::<Result<Vec<_>, _>>()
            .map_err(|err| map_sqlite_error(err, None))?
            .into_iter()
            .collect::<Result<Vec<_>, _>>()?;
        Ok(fetched)
    }

    async fn get_document_by_coords(
        &self,
        library: &LibraryIdentifier,
        path: &DocsPath,
        chunk_index: u32,
    ) -> Result<Option<DocumentIdentifier>, DocStoreError> {
        let _transaction_guard = self.transaction_guard().await;
        let conn = self.connection.lock().await;
        let identifier = conn
            .query_row(
                "SELECT id FROM documents
                 WHERE library = ?1 AND path = ?2 AND chunk_index = ?3",
                params![library.as_str(), path.as_str(), i64::from(chunk_index)],
                |row| row.get::<_, i64>(0),
            )
            .optional()
            .map_err(|err| map_sqlite_error(err, None))?;
        Ok(identifier.map(DocumentIdentifier::from))
    }

    async fn delete_by_path(
        &self,
        library: &LibraryIdentifier,
        path: &DocsPath,
    ) -> Result<(), DocStoreError> {
        let _transaction_guard = self.transaction_guard().await;
        let conn = self.connection.lock().await;
        conn.execute(
            "DELETE FROM documents WHERE library = ?1 AND path = ?2",
            params![library.as_str(), path.as_str()],
        )
        .map_err(|err| map_sqlite_error(err, None))?;
        Ok(())
    }

    async fn get_library(
        &self,
        identifier: &LibraryIdentifier,
    ) -> Result<Option<Library>, DocStoreError> {
        let _transaction_guard = self.transaction_guard().await;
        let conn = self.connection.lock().await;
        conn.query_row(
            "SELECT
                name, display_name, repo, branch, docs_path, base_url, last_synced_sha, last_synced_at,
                staleness_fresh_days, staleness_recent_days, staleness_stale_days,
                description, keywords, commits_behind, origin_head_sha, checked_at
             FROM libraries
             WHERE name = ?1",
            [identifier.as_str()],
            library_from_row,
        )
        .optional()
        .map_err(|err| map_sqlite_error(err, None))?
        .transpose()
    }

    async fn upsert_library(&self, library: &Library) -> Result<(), DocStoreError> {
        let _transaction_guard = self.transaction_guard().await;
        let conn = self.connection.lock().await;
        conn.execute(
            "INSERT INTO libraries (
                name, display_name, repo, branch, docs_path, base_url, last_synced_sha, last_synced_at,
                staleness_fresh_days, staleness_recent_days, staleness_stale_days,
                description, keywords, commits_behind, origin_head_sha, checked_at
             )
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
             ON CONFLICT(name) DO UPDATE SET
                display_name = excluded.display_name,
                repo = excluded.repo,
                branch = excluded.branch,
                docs_path = excluded.docs_path,
                base_url = excluded.base_url,
                last_synced_sha = excluded.last_synced_sha,
                last_synced_at = excluded.last_synced_at,
                staleness_fresh_days = excluded.staleness_fresh_days,
                staleness_recent_days = excluded.staleness_recent_days,
                staleness_stale_days = excluded.staleness_stale_days,
                description = excluded.description,
                keywords = excluded.keywords,
                commits_behind = excluded.commits_behind,
                origin_head_sha = excluded.origin_head_sha,
                checked_at = excluded.checked_at",
            params![
                library.identifier.as_str(),
                library.name.as_str(),
                library.repo.as_str(),
                library.branch,
                library.docs_path.as_str(),
                library.base_url.as_str(),
                library.last_synced_sha.as_ref().map(|sha| sha.as_str()),
                library.last_synced_at.map(|time| time.to_rfc3339()),
                i64::from(library.staleness_thresholds.fresh_days),
                i64::from(library.staleness_thresholds.recent_days),
                i64::from(library.staleness_thresholds.stale_days),
                library.description.as_deref(),
                encode_keywords(&library.keywords)?,
                library.commits_behind as i64,
                library.origin_head_sha.as_ref().map(|sha| sha.as_str()),
                library.checked_at.map(|time| time.to_rfc3339()),
            ],
        )
        .map_err(|err| map_sqlite_error(err, None))?;
        Ok(())
    }

    async fn update_library_freshness(
        &self,
        identifier: &LibraryIdentifier,
        commits_behind: u64,
        origin_head_sha: &CommitSha,
        checked_at: chrono::DateTime<chrono::Utc>,
    ) -> Result<(), DocStoreError> {
        let _transaction_guard = self.transaction_guard().await;
        let conn = self.connection.lock().await;
        conn.execute(
            "UPDATE libraries
             SET commits_behind = ?1, origin_head_sha = ?2, checked_at = ?3
             WHERE name = ?4",
            params![
                commits_behind as i64,
                origin_head_sha.as_str(),
                checked_at.to_rfc3339(),
                identifier.as_str(),
            ],
        )
        .map_err(|err| map_sqlite_error(err, None))?;
        Ok(())
    }

    async fn list_libraries(&self) -> Result<Vec<Library>, DocStoreError> {
        let _transaction_guard = self.transaction_guard().await;
        let conn = self.connection.lock().await;
        let mut statement = conn
            .prepare(
                "SELECT
                    name, display_name, repo, branch, docs_path, base_url, last_synced_sha, last_synced_at,
                    staleness_fresh_days, staleness_recent_days, staleness_stale_days,
                    description, keywords, commits_behind, origin_head_sha, checked_at
                 FROM libraries
                 ORDER BY name",
            )
            .map_err(|err| map_sqlite_error(err, None))?;
        let rows = statement
            .query_map([], library_from_row)
            .map_err(|err| map_sqlite_error(err, None))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|err| map_sqlite_error(err, None))?
            .into_iter()
            .collect()
    }

    async fn nearest_library(
        &self,
        name: &str,
        n: usize,
    ) -> Result<Vec<LibraryIdentifier>, DocStoreError> {
        let _transaction_guard = self.transaction_guard().await;
        let conn = self.connection.lock().await;
        let mut statement = conn
            .prepare("SELECT name FROM libraries")
            .map_err(|err| map_sqlite_error(err, None))?;
        let rows = statement
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|err| map_sqlite_error(err, None))?;
        let names = rows
            .collect::<Result<Vec<_>, _>>()
            .map_err(|err| map_sqlite_error(err, None))?;
        Ok(nearest_library_names(&names, name, n))
    }

    async fn delete_library(&self, identifier: &LibraryIdentifier) -> Result<(), DocStoreError> {
        let _transaction_guard = self.transaction_guard().await;
        let conn = self.connection.lock().await;
        conn.execute(
            "DELETE FROM libraries WHERE name = ?1",
            [identifier.as_str()],
        )
        .map_err(|err| map_sqlite_error(err, None))?;
        Ok(())
    }

    async fn get_blame_entry(
        &self,
        library: &LibraryIdentifier,
        path: &DocsPath,
        sha: &CommitSha,
    ) -> Result<Option<BlameEntry>, DocStoreError> {
        let _transaction_guard = self.transaction_guard().await;
        let conn = self.connection.lock().await;
        conn.query_row(
            "SELECT library, file_path, commit_sha, blame_json, cached_at
             FROM blame_cache
             WHERE library = ?1 AND file_path = ?2 AND commit_sha = ?3",
            params![library.as_str(), path.as_str(), sha.as_str()],
            blame_entry_from_row,
        )
        .optional()
        .map_err(|err| map_sqlite_error(err, None))?
        .transpose()
    }

    async fn upsert_blame_entry(&self, entry: &BlameEntry) -> Result<(), DocStoreError> {
        let _transaction_guard = self.transaction_guard().await;
        let conn = self.connection.lock().await;
        conn.execute(
            "INSERT INTO blame_cache (library, file_path, commit_sha, blame_json, cached_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(library, file_path, commit_sha) DO UPDATE SET
                blame_json = excluded.blame_json,
                cached_at = excluded.cached_at",
            params![
                entry.library.as_str(),
                entry.file_path.as_str(),
                entry.commit_sha.as_str(),
                encode_blame_lines(&entry.blame_lines)?,
                entry.cached_at.to_rfc3339(),
            ],
        )
        .map_err(|err| map_sqlite_error(err, None))?;
        Ok(())
    }

    async fn gc_blame_cache(
        &self,
        library: &LibraryIdentifier,
        path: &DocsPath,
        latest_sha: &CommitSha,
    ) -> Result<u64, DocStoreError> {
        let _transaction_guard = self.transaction_guard().await;
        let conn = self.connection.lock().await;
        let deleted = conn
            .execute(
                "DELETE FROM blame_cache
                 WHERE library = ?1 AND file_path = ?2 AND commit_sha != ?3",
                params![library.as_str(), path.as_str(), latest_sha.as_str()],
            )
            .map_err(|err| map_sqlite_error(err, None))?;
        Ok(deleted as u64)
    }

    async fn delete_blame_cache_for_path(
        &self,
        library: &LibraryIdentifier,
        path: &DocsPath,
    ) -> Result<(), DocStoreError> {
        let _transaction_guard = self.transaction_guard().await;
        let conn = self.connection.lock().await;
        conn.execute(
            "DELETE FROM blame_cache WHERE library = ?1 AND file_path = ?2",
            params![library.as_str(), path.as_str()],
        )
        .map_err(|err| map_sqlite_error(err, None))?;
        Ok(())
    }

    async fn count_documents_by_library(
        &self,
        library: &LibraryIdentifier,
    ) -> Result<u64, DocStoreError> {
        let _transaction_guard = self.transaction_guard().await;
        let conn = self.connection.lock().await;
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM documents WHERE library = ?1",
                params![library.as_str()],
                |row| row.get(0),
            )
            .map_err(|err| map_sqlite_error(err, None))?;
        Ok(count as u64)
    }

    async fn list_document_paths_by_library(
        &self,
        library: &LibraryIdentifier,
    ) -> Result<Vec<DocsPath>, DocStoreError> {
        let _transaction_guard = self.transaction_guard().await;
        let conn = self.connection.lock().await;
        let mut statement = conn
            .prepare("SELECT DISTINCT path FROM documents WHERE library = ?1 ORDER BY path")
            .map_err(|err| map_sqlite_error(err, None))?;
        let rows = statement
            .query_map(params![library.as_str()], |row| row.get::<_, String>(0))
            .map_err(|err| map_sqlite_error(err, None))?;
        let paths = rows
            .collect::<Result<Vec<_>, _>>()
            .map_err(|err| map_sqlite_error(err, None))?
            .into_iter()
            .filter_map(|path_str| DocsPath::new(&path_str).ok())
            .collect();
        Ok(paths)
    }

    async fn count_chunks_by_path(
        &self,
        library: &LibraryIdentifier,
        path: &DocsPath,
    ) -> Result<u64, DocStoreError> {
        let _transaction_guard = self.transaction_guard().await;
        let conn = self.connection.lock().await;
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM documents WHERE library = ?1 AND path = ?2",
                params![library.as_str(), path.as_str()],
                |row| row.get(0),
            )
            .map_err(|err| map_sqlite_error(err, None))?;
        Ok(count as u64)
    }

    async fn get_metrics_summary(
        &self,
        window_hours: u32,
    ) -> Result<MetricsSummary, DocStoreError> {
        let _transaction_guard = self.transaction_guard().await;
        let conn = self.connection.lock().await;

        // Search count and latency stats over the last `window_hours` hours.
        let search_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM metrics_events
                 WHERE event_type = 'search'
                   AND timestamp >= datetime('now', printf('-%d hours', ?1))",
                params![window_hours],
                |row| row.get(0),
            )
            .map_err(|err| map_sqlite_error(err, None))?;

        // Latency values (ms) for all search events sorted for percentile calc.
        let latencies: Vec<f64> = {
            let mut statement = conn
                .prepare(
                    "SELECT CAST(latency_ms AS REAL) FROM metrics_events
                     WHERE event_type = 'search'
                       AND latency_ms IS NOT NULL
                       AND timestamp >= datetime('now', printf('-%d hours', ?1))
                     ORDER BY latency_ms ASC",
                )
                .map_err(|err| map_sqlite_error(err, None))?;
            statement
                .query_map(params![window_hours], |row| row.get::<_, f64>(0))
                .map_err(|err| map_sqlite_error(err, None))?
                .filter_map(|r| r.ok())
                .collect()
        };

        let avg_latency_ms = if latencies.is_empty() {
            0.0
        } else {
            latencies.iter().sum::<f64>() / latencies.len() as f64
        };

        let p95_latency_ms = if latencies.is_empty() {
            0.0
        } else {
            let index =
                ((0.95 * (latencies.len() as f64 - 1.0)).round() as usize).min(latencies.len() - 1);
            latencies[index]
        };

        // Error count: any event with status = 'error' in the window.
        let index_error_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM metrics_events
                 WHERE status = 'error'
                   AND timestamp >= datetime('now', printf('-%d hours', ?1))",
                params![window_hours],
                |row| row.get(0),
            )
            .map_err(|err| map_sqlite_error(err, None))?;

        Ok(MetricsSummary {
            search_count: search_count as u64,
            avg_latency_ms,
            p95_latency_ms,
            index_error_count: index_error_count as u64,
        })
    }
}

/// Threshold above which a Jaro-Winkler similarity score counts as a
/// "did you mean" candidate. Matches the use-case preset registry threshold so
/// CLI/MCP suggestions behave consistently across both surfaces.
const NEAREST_LIBRARY_SIMILARITY_THRESHOLD: f64 = 0.8;

/// Ranks `candidates` by Jaro-Winkler similarity to `query`, keeps only those
/// at or above [`NEAREST_LIBRARY_SIMILARITY_THRESHOLD`], and returns the top
/// `n` as parsed [`LibraryIdentifier`]s, best-match first.
///
/// Ties on score are broken by the candidate name (ascending) for determinism.
/// Names that fail `LibraryIdentifier::new` (should not happen for stored rows)
/// are silently dropped rather than surfaced as an error.
fn nearest_library_names(candidates: &[String], query: &str, n: usize) -> Vec<LibraryIdentifier> {
    // Stored identifiers are lowercase kebab-case while callers query in natural
    // case (e.g. "NextJS"). Case-fold both sides so similarity reflects spelling,
    // not casing.
    let query = query.to_lowercase();
    let mut scored: Vec<(f64, &str)> = candidates
        .iter()
        .map(|candidate| {
            (
                strsim::jaro_winkler(&query, &candidate.to_lowercase()),
                candidate.as_str(),
            )
        })
        .filter(|(score, _)| *score >= NEAREST_LIBRARY_SIMILARITY_THRESHOLD)
        .collect();

    scored.sort_by(|(left_score, left_name), (right_score, right_name)| {
        right_score
            .partial_cmp(left_score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| left_name.cmp(right_name))
    });

    scored
        .into_iter()
        .take(n)
        .filter_map(|(_, candidate)| LibraryIdentifier::new(candidate).ok())
        .collect()
}

fn document_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Result<Document, DocStoreError>> {
    let identifier = row.get::<_, i64>(0)?;
    let library = row.get::<_, String>(1)?;
    let path = row.get::<_, String>(2)?;
    let chunk_index = row.get::<_, i64>(3)?;
    let title = row.get::<_, String>(4)?;
    let content = row.get::<_, String>(5)?;
    let url = row.get::<_, String>(6)?;
    let line_start = row.get::<_, i64>(7)?;
    let line_end = row.get::<_, i64>(8)?;
    let last_updated = row.get::<_, String>(9)?;
    let signatures = row.get::<_, Option<String>>(10)?;
    let language = row.get::<_, Option<String>>(11)?;
    let is_code = row.get::<_, i64>(12)?;

    Ok((|| {
        let mut document = Document::new(
            DocumentIdentifier::from(identifier),
            LibraryIdentifier::new(library).map_err(corruption_from_validation)?,
            DocsPath::new(path).map_err(corruption_from_validation)?,
            u32::try_from(chunk_index).map_err(|_| corruption("invalid chunk_index"))?,
            Title::new(title).map_err(corruption_from_validation)?,
            ChunkContent::new(content).map_err(corruption_from_validation)?,
            url_from_storage(url)?,
            u32::try_from(line_start).map_err(|_| corruption("invalid line_start"))?,
            u32::try_from(line_end).map_err(|_| corruption("invalid line_end"))?,
            parse_time(&last_updated)?,
            decode_function_signatures(signatures.as_deref())?,
            None,
        );
        // `Document::new` defaults `language`/`is_code` to keep its signature
        // stable; the persisted snippet metadata is the source of truth on read.
        document.language = language;
        document.is_code = is_code != 0;
        Ok(document)
    })())
}

fn library_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Result<Library, DocStoreError>> {
    let identifier = row.get::<_, String>(0)?;
    let display_name = row.get::<_, String>(1)?;
    let repo = row.get::<_, String>(2)?;
    let branch = row.get::<_, String>(3)?;
    let docs_path = row.get::<_, String>(4)?;
    let base_url = row.get::<_, String>(5)?;
    let last_synced_sha = row.get::<_, Option<String>>(6)?;
    let last_synced_at = row.get::<_, Option<String>>(7)?;
    let fresh_days = row.get::<_, i64>(8)?;
    let recent_days = row.get::<_, i64>(9)?;
    let stale_days = row.get::<_, i64>(10)?;
    let description = row.get::<_, Option<String>>(11)?;
    let keywords = row.get::<_, String>(12)?;
    let commits_behind = row.get::<_, i64>(13)?;
    let origin_head_sha = row.get::<_, Option<String>>(14)?;
    let checked_at = row.get::<_, Option<String>>(15)?;

    Ok((|| {
        let identifier = LibraryIdentifier::new(identifier).map_err(corruption_from_validation)?;
        let mut library = Library::new(
            identifier.clone(),
            LibraryName::new(display_name).map_err(corruption_from_validation)?,
            BaseUrl::new(repo).map_err(corruption_from_validation)?,
            branch,
            DocsPath::new(docs_path).map_err(corruption_from_validation)?,
            BaseUrl::new(base_url).map_err(corruption_from_validation)?,
        );
        library.description = description;
        library.keywords = decode_keywords(&keywords)?;
        library.staleness_thresholds = StalenessThresholds::new(
            u32::try_from(fresh_days).map_err(|_| corruption("invalid fresh threshold"))?,
            u32::try_from(recent_days).map_err(|_| corruption("invalid recent threshold"))?,
            u32::try_from(stale_days).map_err(|_| corruption("invalid stale threshold"))?,
        )
        .map_err(corruption_from_validation)?;
        if let Some(sha) = last_synced_sha {
            let synced_at = last_synced_at
                .as_deref()
                .ok_or_else(|| corruption("last_synced_sha without last_synced_at"))?;
            library.update_synced_sha(
                CommitSha::new(sha).map_err(corruption_from_validation)?,
                parse_time(synced_at)?,
            );
        }
        // `update_synced_sha` optimistically marks the library current; the
        // persisted columns are the source of truth for the last remote
        // (`outdated`) check, so restore them here.
        library.commits_behind = u64::try_from(commits_behind).unwrap_or(0);
        library.origin_head_sha = match origin_head_sha {
            Some(sha) => Some(CommitSha::new(sha).map_err(corruption_from_validation)?),
            None => None,
        };
        library.checked_at = match checked_at {
            Some(at) => Some(parse_time(&at)?),
            None => None,
        };
        Ok(library)
    })())
}

fn blame_entry_from_row(
    row: &rusqlite::Row<'_>,
) -> rusqlite::Result<Result<BlameEntry, DocStoreError>> {
    let library = row.get::<_, String>(0)?;
    let file_path = row.get::<_, String>(1)?;
    let commit_sha = row.get::<_, String>(2)?;
    let blame_json = row.get::<_, String>(3)?;
    let cached_at = row.get::<_, String>(4)?;

    Ok((|| {
        Ok(BlameEntry::new(
            LibraryIdentifier::new(library).map_err(corruption_from_validation)?,
            DocsPath::new(file_path).map_err(corruption_from_validation)?,
            CommitSha::new(commit_sha).map_err(corruption_from_validation)?,
            decode_blame_lines(&blame_json)?,
            parse_time(&cached_at)?,
        ))
    })())
}

fn encode_function_signatures(
    signatures: &[FunctionSignature],
) -> Result<Option<String>, DocStoreError> {
    if signatures.is_empty() {
        return Ok(None);
    }
    serde_json::to_string(signatures)
        .map(Some)
        .map_err(corruption_from_error)
}

fn decode_function_signatures(
    value: Option<&str>,
) -> Result<Vec<FunctionSignature>, DocStoreError> {
    match value {
        Some(value) => serde_json::from_str(value).map_err(corruption_from_error),
        None => Ok(vec![]),
    }
}

/// Encodes library discovery keywords as a JSON array text column.
///
/// JSON (rather than a delimited string) is used so that arbitrary keyword
/// content is preserved unambiguously and the stored order round-trips exactly.
/// An empty list encodes as `"[]"` to match the column default.
fn encode_keywords(keywords: &[String]) -> Result<String, DocStoreError> {
    serde_json::to_string(keywords).map_err(corruption_from_error)
}

/// Decodes the `libraries.keywords` JSON array text column back into an ordered
/// keyword list. The column is `NOT NULL DEFAULT '[]'`, so a missing value is
/// not expected; a malformed value surfaces as a corruption error.
fn decode_keywords(value: &str) -> Result<Vec<String>, DocStoreError> {
    serde_json::from_str(value).map_err(corruption_from_error)
}

#[derive(Debug, Serialize, Deserialize)]
struct BlameLineRow {
    sha: String,
    author_time: String,
}

fn encode_blame_lines(lines: &HashMap<u32, BlameLineInfo>) -> Result<String, DocStoreError> {
    let rows = lines
        .iter()
        .map(|(line, info)| {
            (
                *line,
                BlameLineRow {
                    sha: info.sha.as_str().to_string(),
                    author_time: info.author_time.to_rfc3339(),
                },
            )
        })
        .collect::<HashMap<_, _>>();
    serde_json::to_string(&rows).map_err(corruption_from_error)
}

fn decode_blame_lines(value: &str) -> Result<HashMap<u32, BlameLineInfo>, DocStoreError> {
    let rows: HashMap<u32, BlameLineRow> =
        serde_json::from_str(value).map_err(corruption_from_error)?;
    rows.into_iter()
        .map(|(line, row)| {
            Ok((
                line,
                BlameLineInfo::new(
                    CommitSha::new(row.sha).map_err(corruption_from_validation)?,
                    parse_time(&row.author_time)?,
                ),
            ))
        })
        .collect()
}

fn url_from_storage(value: String) -> Result<Url, DocStoreError> {
    if value.is_empty() {
        return Ok(Url::default());
    }
    Url::new(value).map_err(corruption_from_validation)
}

fn parse_time(value: &str) -> Result<DateTime<Utc>, DocStoreError> {
    DateTime::parse_from_rfc3339(value)
        .map(|time| time.with_timezone(&Utc))
        .map_err(corruption_from_error)
}

fn corruption(detail: impl Into<String>) -> DocStoreError {
    DocStoreError::Corruption {
        detail: detail.into(),
    }
}

fn corruption_from_error(error: impl std::fmt::Display) -> DocStoreError {
    corruption(error.to_string())
}

fn corruption_from_validation(error: polydocs_domain::ValidationError) -> DocStoreError {
    corruption(error.to_string())
}

fn map_sqlite_error(error: rusqlite::Error, query: Option<&str>) -> DocStoreError {
    if let Some(query) = query
        && is_fts5_syntax_error(&error)
    {
        return DocStoreError::Fts5SyntaxError {
            query: query.to_string(),
        };
    }

    match &error {
        rusqlite::Error::SqliteFailure(sqlite_error, message) => match sqlite_error.code {
            rusqlite::ErrorCode::ConstraintViolation => {
                DocStoreError::Constraint(message.clone().unwrap_or_else(|| error.to_string()))
            }
            rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked => {
                DocStoreError::Busy(error.to_string())
            }
            rusqlite::ErrorCode::DatabaseCorrupt | rusqlite::ErrorCode::NotADatabase => {
                DocStoreError::Corruption {
                    detail: message.clone().unwrap_or_else(|| error.to_string()),
                }
            }
            _ => DocStoreError::Sqlite(error.to_string()),
        },
        _ => DocStoreError::Sqlite(error.to_string()),
    }
}

fn is_fts5_syntax_error(error: &rusqlite::Error) -> bool {
    let message = error.to_string().to_ascii_lowercase();
    message.contains("fts5") && message.contains("syntax")
}

#[cfg(test)]
mod nearest_library_tests {
    use super::nearest_library_names;

    fn names(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    #[test]
    fn suggests_close_match_above_threshold() {
        let candidates = names(&["nextjs", "react", "tokio"]);
        let suggestions = nearest_library_names(&candidates, "nextjss", 3);
        assert_eq!(
            suggestions
                .iter()
                .map(|identifier| identifier.as_str())
                .collect::<Vec<_>>(),
            vec!["nextjs"],
            "nearest('nextjss') must suggest 'nextjs'"
        );
    }

    #[test]
    fn suggests_nothing_for_unrelated_query() {
        let candidates = names(&["nextjs", "react", "tokio"]);
        let suggestions = nearest_library_names(&candidates, "python", 3);
        assert!(
            suggestions.is_empty(),
            "nearest('python') must suggest nothing, got: {suggestions:?}"
        );
    }

    #[test]
    fn caps_at_n_and_orders_best_first() {
        let candidates = names(&["react", "preact", "reactjs"]);
        let suggestions = nearest_library_names(&candidates, "react", 2);
        assert_eq!(suggestions.len(), 2, "must cap at n=2");
        assert_eq!(
            suggestions[0].as_str(),
            "react",
            "exact match must rank first"
        );
    }

    #[test]
    fn matching_is_case_insensitive() {
        // Stored library identifiers are lowercase kebab-case, but agents query
        // in natural case. Both a mixed-case and an all-caps query must surface
        // the lowercase identifier.
        let candidates = names(&["nextjs", "react", "tokio"]);
        for query in ["NextJS", "NEXTJS"] {
            let suggestions = nearest_library_names(&candidates, query, 3);
            assert_eq!(
                suggestions
                    .iter()
                    .map(|identifier| identifier.as_str())
                    .collect::<Vec<_>>(),
                vec!["nextjs"],
                "nearest('{query}') must suggest 'nextjs'"
            );
        }
    }
}
