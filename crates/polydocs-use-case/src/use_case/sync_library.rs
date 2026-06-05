use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use chrono::{DateTime, Utc};
use polydocs_domain::{
    BaseUrl, Chunk, Chunker, ChunkingService, Cloner, CommitSha, DocStore, DocsPath, Document,
    DocumentIdentifier, Embedder, GitClient, Library, LibraryIdentifier, ParsedDocument,
    ParserRegistry, UnitOfWork, UnitOfWorkError, UnitOfWorkRepositories, Url,
};

use crate::dto::{LibrarySyncResult, SyncLibraryInput, SyncLibraryOutput};
use crate::error::SyncLibraryUseCaseError;

/// Maximum size of a single source file that will be read and indexed.
///
/// Files larger than this are skipped-and-warned (not aborted), mirroring
/// `add_library`. See `add_library::MAX_INDEXABLE_FILE_BYTES`.
const MAX_INDEXABLE_FILE_BYTES: u64 = 5 * 1024 * 1024;

// ─────────────────────────────────────────────────────────────────────────────
// SyncLibraryUseCase
// ─────────────────────────────────────────────────────────────────────────────

/// DD-105: Differential re-index use case (UC-005).
///
/// Compares `last_synced_sha` against the current remote HEAD.  When they are
/// equal (and `input.force` is `false`) the call is a no-op.  Otherwise only
/// the files that changed in the diff are re-indexed; deleted files are removed
/// from the store.  All DB mutations (write / upsert-library / gc-blame-cache)
/// are committed in a single `UnitOfWork` transaction.
///
/// When the environment variable `POLYDOCS_OFFLINE=1` is set the call fails
/// immediately with `SyncLibraryUseCaseError::OfflineModeActive`.
pub struct SyncLibraryUseCase<UoW, ClonePort, ParserReg, EmbedPort, DocStorePort>
where
    UoW: UnitOfWork,
    ClonePort: Cloner,
    ParserReg: ParserRegistry,
    EmbedPort: Embedder,
    DocStorePort: DocStore,
{
    unit_of_work: Arc<UoW>,
    cloner: Arc<ClonePort>,
    parser_registry: Arc<ParserReg>,
    embedder: Arc<EmbedPort>,
    doc_store: Arc<DocStorePort>,
    git_client: Arc<dyn GitClient>,
    chunking_service: ChunkingService,
    clone_root: PathBuf,
    offline: bool,
}

impl<UoW, ClonePort, ParserReg, EmbedPort, DocStorePort>
    SyncLibraryUseCase<UoW, ClonePort, ParserReg, EmbedPort, DocStorePort>
where
    UoW: UnitOfWork,
    ClonePort: Cloner,
    ParserReg: ParserRegistry,
    EmbedPort: Embedder,
    DocStorePort: DocStore,
{
    pub fn new(
        unit_of_work: Arc<UoW>,
        cloner: Arc<ClonePort>,
        parser_registry: Arc<ParserReg>,
        embedder: Arc<EmbedPort>,
        doc_store: Arc<DocStorePort>,
        clone_root: PathBuf,
        git_client: Arc<dyn GitClient>,
    ) -> Self {
        let offline = std::env::var("POLYDOCS_OFFLINE").as_deref() == Ok("1");
        Self {
            unit_of_work,
            cloner,
            parser_registry,
            embedder,
            doc_store,
            git_client,
            chunking_service: ChunkingService::default(),
            clone_root,
            offline,
        }
    }

    /// Override the offline flag for testing without touching the environment.
    ///
    /// This method is intentionally `#[cfg(test)]` only so that it does not
    /// appear in production code.
    #[cfg(test)]
    pub fn with_offline(mut self, offline: bool) -> Self {
        self.offline = offline;
        self
    }

    /// Execute the sync pipeline for one or all indexed libraries.
    ///
    /// # Errors
    ///
    /// - `OfflineModeActive` when `POLYDOCS_OFFLINE=1` is set.
    /// - `NotFound` when `input.library_name` does not match any indexed library.
    /// - `Network` for remote fetch / diff failures.
    /// - `Parse` / `Write` / `Transaction` / `Store` for pipeline failures.
    pub async fn execute(
        &self,
        input: SyncLibraryInput,
    ) -> Result<SyncLibraryOutput, SyncLibraryUseCaseError> {
        // Fail fast when offline mode is active.
        if self.offline {
            return Err(SyncLibraryUseCaseError::OfflineModeActive);
        }

        let libraries = self.resolve_target_libraries(&input.library_name).await?;

        let mut synced = Vec::with_capacity(libraries.len());
        for library in libraries {
            let result = self
                .sync_one_library(library, input.force, input.no_embed)
                .await?;
            synced.push(result);
        }

        Ok(SyncLibraryOutput {
            synced_libraries: synced,
        })
    }

    // ── private helpers ────────────────────────────────────────────────────

    /// Returns the list of libraries to sync.  When `library_name` is `None`
    /// all indexed libraries are returned.  When a name is given the library
    /// must exist or `NotFound` is returned.
    async fn resolve_target_libraries(
        &self,
        library_name: &Option<String>,
    ) -> Result<Vec<Library>, SyncLibraryUseCaseError> {
        match library_name {
            None => {
                let libraries = self.doc_store.list_libraries().await?;
                Ok(libraries)
            }
            Some(name) => {
                let identifier = LibraryIdentifier::new(name)
                    .map_err(|_| SyncLibraryUseCaseError::NotFound { name: name.clone() })?;
                let library = self
                    .doc_store
                    .get_library(&identifier)
                    .await?
                    .ok_or_else(|| SyncLibraryUseCaseError::NotFound { name: name.clone() })?;
                Ok(vec![library])
            }
        }
    }

    /// Run the full sync pipeline for a single library.
    async fn sync_one_library(
        &self,
        library: Library,
        force: bool,
        no_embed: bool,
    ) -> Result<LibrarySyncResult, SyncLibraryUseCaseError> {
        let start = Instant::now();
        let library_name = library.name.as_str().to_string();

        // Step 1: Fetch remote HEAD (transaction-external I/O)
        let new_sha = self
            .cloner
            .fetch_head_sha(&library.repo, &library.branch)
            .await?;

        // Step 2: no-op check
        if !force {
            if let Some(ref last_sha) = library.last_synced_sha {
                if last_sha == &new_sha {
                    return Ok(LibrarySyncResult {
                        library: library_name,
                        changed_file_count: 0,
                        added_chunk_count: 0,
                        removed_file_count: 0,
                        new_sha: new_sha.as_str().to_string(),
                        skipped_file_count: 0,
                        elapsed_ms: start.elapsed().as_millis() as u64,
                    });
                }
            }
        }

        // Step 3: Fetch and update the local clone to new_sha before diffing
        //         and parsing. Without this, diff_paths cannot find new commits
        //         in the local graph and filesystem files remain stale.
        let repo_path = self.clone_root.join(library.identifier.as_str());
        self.cloner
            .fetch_and_checkout(&repo_path, &library.branch, &library.docs_path, &new_sha)
            .await?;

        // Step 4: Get changed paths via docs_path-filtered diff (or all files on
        //         full rebuild / first sync).
        let changed_paths = self
            .get_changed_paths(&library, &repo_path, &new_sha, force)
            .await?;

        // Determine deleted vs. modified/added paths.
        let docs_dir = repo_path.join(library.docs_path.as_str());
        let (existing_paths, deleted_paths) = partition_changed_paths(&changed_paths, &docs_dir);

        let deleted_count = deleted_paths.len();

        // Step 4: Parse + Chunk + Embed changed files (transaction-external CPU/I/O)
        let extensions = default_extensions();
        let (parsed_files, skipped_file_count) =
            collect_and_parse_files(&docs_dir, &extensions, self.parser_registry.as_ref()).await?;

        // Filter to only the files that changed.
        let changed_set: std::collections::HashSet<&str> =
            existing_paths.iter().map(|p| p.as_str()).collect();

        let filtered_parsed: Vec<(DocsPath, ParsedDocument)> = parsed_files
            .into_iter()
            .filter(|(path, _)| changed_set.contains(path.as_str()))
            .collect();

        let chunks_per_file: Vec<(DocsPath, Vec<Chunk>)> = filtered_parsed
            .iter()
            .filter_map(|(path, parsed)| {
                let chunks =
                    match <ChunkingService as Chunker>::chunk(&self.chunking_service, parsed, path)
                    {
                        Ok(chunks) => chunks,
                        Err(error) => {
                            eprintln!("warn: chunking failed for {}: {error}", path.as_str());
                            return None;
                        }
                    };
                if chunks.is_empty() {
                    return None;
                }
                Some((path.clone(), chunks))
            })
            .collect();

        // File-level staleness: blame each changed file once (REQ-NF-003
        // per-file cache lives in the GitClient impl) and fold to the latest
        // author-time. This also POPULATES blame_cache (the client upserts on
        // blame), so the `gc_blame_cache` calls below operate on real rows.
        // `repo_path` is the clone root (repo root); blame paths are
        // reconstructed repo-root-relative inside `file_last_updated`.
        let last_updated_per_file = build_last_updated_per_file(
            self.git_client.as_ref(),
            &repo_path,
            &library.identifier,
            &library.docs_path,
            &chunks_per_file,
        )
        .await;

        let documents = if no_embed {
            build_documents_without_embed(
                &chunks_per_file,
                &library.identifier,
                &library.base_url,
                &library.docs_path,
                &last_updated_per_file,
            )?
        } else {
            build_documents_with_embed(
                &chunks_per_file,
                &library.identifier,
                &library.base_url,
                &library.docs_path,
                self.embedder.as_ref(),
                &last_updated_per_file,
            )
            .await?
        };

        let added_chunk_count = documents.len() as i64;
        let changed_file_count = chunks_per_file.len() as u64 + deleted_paths.len() as u64;

        // Step 5: Commit all mutations in a single UoW transaction.
        let mut updated_library = library.clone();
        updated_library.update_synced_sha(new_sha.clone(), chrono::Utc::now());

        let library_identifier = library.identifier.clone();
        let new_sha_str = new_sha.as_str().to_string();

        self.unit_of_work
            .execute(Box::new(move |repos| {
                Box::pin(async move {
                    // Delete-before-write: clear existing chunks for every
                    // re-indexed file first so a file that now produces fewer
                    // chunks leaves no stale surplus rows behind (BUG3).
                    for path in &existing_paths {
                        repos
                            .writer()
                            .delete_documents_by_path(&library_identifier, path)
                            .await
                            .map_err(|error| UnitOfWorkError::Operation(error.to_string()))?;
                    }

                    // Write new/updated documents.
                    repos
                        .writer()
                        .write_documents(&library_identifier, &documents)
                        .await
                        .map_err(|error| UnitOfWorkError::Operation(error.to_string()))?;

                    // Remove chunks for deleted files and clean up their blame_cache rows.
                    for path in &deleted_paths {
                        repos
                            .writer()
                            .delete_documents_by_path(&library_identifier, path)
                            .await
                            .map_err(|error| UnitOfWorkError::Operation(error.to_string()))?;
                        repos
                            .doc_store()
                            .delete_blame_cache_for_path(&library_identifier, path)
                            .await
                            .map_err(|error| UnitOfWorkError::Operation(error.to_string()))?;
                    }

                    // Update last_synced_sha on the library record.
                    repos
                        .doc_store()
                        .upsert_library(&updated_library)
                        .await
                        .map_err(|error| UnitOfWorkError::Operation(error.to_string()))?;

                    // GC blame_cache for all changed (existing) paths.
                    let new_commit_sha = CommitSha::new(&new_sha_str)
                        .map_err(|error| UnitOfWorkError::Operation(error.to_string()))?;
                    for path in &existing_paths {
                        repos
                            .doc_store()
                            .gc_blame_cache(&library_identifier, path, &new_commit_sha)
                            .await
                            .map_err(|error| UnitOfWorkError::Operation(error.to_string()))?;
                    }

                    Ok(())
                })
            }))
            .await?;

        let elapsed_ms = start.elapsed().as_millis() as u64;

        Ok(LibrarySyncResult {
            library: library_name,
            changed_file_count,
            added_chunk_count,
            removed_file_count: deleted_count as u64,
            new_sha: new_sha.as_str().to_string(),
            skipped_file_count,
            elapsed_ms,
        })
    }

    /// Returns the changed `DocsPath` list for a library.
    ///
    /// When `force` is `true` or no `last_synced_sha` exists, the entire docs
    /// directory is treated as changed (all files are re-indexed).  Otherwise
    /// `Cloner::diff_paths` is used to obtain only the changed subset.
    async fn get_changed_paths(
        &self,
        library: &Library,
        repo_path: &std::path::Path,
        new_sha: &CommitSha,
        force: bool,
    ) -> Result<Vec<DocsPath>, SyncLibraryUseCaseError> {
        if force || library.last_synced_sha.is_none() {
            // Full rebuild: collect every file currently present under docs_path.
            // Paths are docs-dir-relative ("guide.md"), matching how
            // `collect_and_parse_files` keys parsed files and how rows are stored
            // in `documents.path`. Prefixing with `docs_path` here would make
            // `partition_changed_paths` join a doubled prefix
            // ("<docs_dir>/docs/guide.md"), classify every file as deleted, and
            // re-index nothing.
            let docs_dir = repo_path.join(library.docs_path.as_str());
            let mut changed: Vec<DocsPath> =
                collect_files_recursive(&docs_dir, &default_extensions())
                    .into_iter()
                    .filter_map(|entry_path| {
                        let relative = entry_path.strip_prefix(&docs_dir).ok()?;
                        DocsPath::new(relative.to_string_lossy()).ok()
                    })
                    .collect();

            // Files tracked in the DB but no longer present on disk are deleted
            // files; include them so `partition_changed_paths` routes them to the
            // deleted set and their chunks are removed.
            let tracked = self
                .doc_store
                .list_document_paths_by_library(&library.identifier)
                .await?;
            for path in tracked {
                if !changed.contains(&path) {
                    changed.push(path);
                }
            }
            return Ok(changed);
        }

        let Some(old_sha) = library.last_synced_sha.as_ref() else {
            return Ok(vec![]);
        };
        let changed = self
            .cloner
            .diff_paths(repo_path, old_sha, new_sha, &library.docs_path)
            .await?;

        Ok(changed)
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// File-system helpers
// ─────────────────────────────────────────────────────────────────────────────

fn default_extensions() -> Vec<String> {
    vec![
        "md".to_string(),
        "mdx".to_string(),
        "rst".to_string(),
        "adoc".to_string(),
        "lhs".to_string(),
    ]
}

/// Partitions changed paths into (existing, deleted) by checking the filesystem.
fn partition_changed_paths(
    changed_paths: &[DocsPath],
    docs_dir: &std::path::Path,
) -> (Vec<DocsPath>, Vec<DocsPath>) {
    let mut existing = Vec::new();
    let mut deleted = Vec::new();

    for path in changed_paths {
        let full_path = docs_dir.join(path.as_str());
        if full_path.exists() {
            existing.push(path.clone());
        } else {
            deleted.push(path.clone());
        }
    }

    (existing, deleted)
}

/// Walks `docs_dir`, filters by `extensions`, and parses each file. Returns the
/// `(DocsPath, ParsedDocument)` pairs together with the number of files skipped.
///
/// Soft-degrade contract (indexing-pipeline-7 mirror): one bad file must never
/// abort the multi-library sync loop. A file is skipped-and-warned (and counted)
/// when it has an invalid path, exceeds [`MAX_INDEXABLE_FILE_BYTES`], is
/// unreadable, is not valid UTF-8 / is binary, or its parser rejects it.
async fn collect_and_parse_files(
    docs_dir: &std::path::Path,
    extensions: &[String],
    parser_registry: &dyn ParserRegistry,
) -> Result<(Vec<(DocsPath, ParsedDocument)>, u64), SyncLibraryUseCaseError> {
    let mut results = Vec::new();
    let mut skipped: u64 = 0;

    let entry_paths = collect_files_recursive(docs_dir, extensions);

    for entry_path in entry_paths {
        let extension = entry_path
            .extension()
            .and_then(|os_str| os_str.to_str())
            .unwrap_or("");

        let Some(parser) = parser_registry.get_parser(extension) else {
            continue;
        };

        let relative_path = entry_path
            .strip_prefix(docs_dir)
            .unwrap_or(&entry_path)
            .to_string_lossy()
            .to_string();

        let docs_path = match DocsPath::new(&relative_path) {
            Ok(docs_path) => docs_path,
            Err(error) => {
                eprintln!("warn: skipping file with invalid path '{relative_path}': {error}");
                skipped += 1;
                continue;
            }
        };

        // Size guard BEFORE reading the file into memory.
        if let Ok(metadata) = std::fs::metadata(&entry_path) {
            if metadata.len() > MAX_INDEXABLE_FILE_BYTES {
                eprintln!(
                    "warn: skipping oversized file '{}': {} bytes > {} limit",
                    entry_path.display(),
                    metadata.len(),
                    MAX_INDEXABLE_FILE_BYTES
                );
                skipped += 1;
                continue;
            }
        }

        let Ok(bytes) = std::fs::read(&entry_path) else {
            eprintln!(
                "warn: skipping unreadable or non-UTF8/binary file '{}'",
                entry_path.display()
            );
            skipped += 1;
            continue;
        };

        let Some(content) = decode_utf8_text(&bytes) else {
            eprintln!(
                "warn: skipping unreadable or non-UTF8/binary file '{}'",
                entry_path.display()
            );
            skipped += 1;
            continue;
        };

        let parsed = match parser.parse(&content, &docs_path).await {
            Ok(parsed) => parsed,
            Err(error) => {
                eprintln!(
                    "warn: skipping file '{}': parse failed: {error}",
                    docs_path.as_str()
                );
                skipped += 1;
                continue;
            }
        };

        results.push((docs_path, parsed));
    }

    Ok((results, skipped))
}

/// Decodes raw file bytes as UTF-8 text, rejecting binary content.
///
/// Returns `None` when the bytes contain a NUL byte (the same cheap heuristic
/// git uses to detect binary files) or are not valid UTF-8.
fn decode_utf8_text(bytes: &[u8]) -> Option<String> {
    if bytes.contains(&0) {
        return None;
    }
    std::str::from_utf8(bytes).ok().map(str::to_owned)
}

/// Recursively collects absolute file paths filtered by extension.
fn collect_files_recursive(
    root: &std::path::Path,
    extensions: &[String],
) -> Vec<std::path::PathBuf> {
    let mut files = Vec::new();
    if !root.is_dir() {
        return files;
    }
    let Ok(read_dir) = std::fs::read_dir(root) else {
        return files;
    };
    for entry in read_dir.flatten() {
        let path = entry.path();
        if path.is_dir() {
            files.extend(collect_files_recursive(&path, extensions));
        } else if let Some(extension) = path.extension().and_then(|os_str| os_str.to_str()) {
            if extensions.iter().any(|allowed| allowed == extension) {
                files.push(path);
            }
        }
    }
    files
}

// ─────────────────────────────────────────────────────────────────────────────
// Staleness helpers (file-level git blame)
// ─────────────────────────────────────────────────────────────────────────────

/// Resolve the FILE-level last-edit time for a single file via git blame.
///
/// Returns the maximum `author_time` over ALL blame lines (the file's latest
/// edit time). Mirrors `add_library::file_last_updated`: blame paths are
/// repo-root-relative (`docs/<file>`) while the pipeline file_path is
/// `docs_path`-relative; reconstruction is asserted in tests. On any
/// `GitClientError` or empty blame map, soft-degrades to `fallback` with a
/// warning and never aborts the sync.
async fn file_last_updated(
    git_client: &dyn GitClient,
    repo_path: &Path,
    library: &LibraryIdentifier,
    docs_path: &DocsPath,
    file_path: &DocsPath,
    fallback: DateTime<Utc>,
) -> DateTime<Utc> {
    let repo_relative_raw = format!(
        "{}/{}",
        docs_path.as_str().trim_end_matches('/'),
        file_path.as_str()
    );
    let repo_relative = match DocsPath::new(&repo_relative_raw) {
        Ok(path) => path,
        Err(error) => {
            eprintln!(
                "warn: cannot build blame path '{repo_relative_raw}': {error}; \
                 using index time for last_updated"
            );
            return fallback;
        }
    };

    match git_client.blame(repo_path, library, &repo_relative).await {
        Ok(entry) => entry
            .blame_lines
            .values()
            .map(|line| line.author_time)
            .max()
            .unwrap_or_else(|| {
                eprintln!(
                    "warn: blame for '{}' returned no lines; using index time for last_updated",
                    repo_relative.as_str()
                );
                fallback
            }),
        Err(error) => {
            eprintln!(
                "warn: blame failed for '{}': {error}; using index time for last_updated",
                repo_relative.as_str()
            );
            fallback
        }
    }
}

/// Build the `file_path -> last_updated` map by blaming each changed file once.
async fn build_last_updated_per_file(
    git_client: &dyn GitClient,
    repo_path: &Path,
    library: &LibraryIdentifier,
    docs_path: &DocsPath,
    chunks_per_file: &[(DocsPath, Vec<Chunk>)],
) -> HashMap<DocsPath, DateTime<Utc>> {
    let mut last_updated_per_file = HashMap::with_capacity(chunks_per_file.len());
    for (file_path, _chunks) in chunks_per_file {
        let last_updated = file_last_updated(
            git_client,
            repo_path,
            library,
            docs_path,
            file_path,
            Utc::now(),
        )
        .await;
        last_updated_per_file.insert(file_path.clone(), last_updated);
    }
    last_updated_per_file
}

// ─────────────────────────────────────────────────────────────────────────────
// Document builder helpers
// ─────────────────────────────────────────────────────────────────────────────

fn build_documents_without_embed(
    chunks_per_file: &[(DocsPath, Vec<Chunk>)],
    library_identifier: &LibraryIdentifier,
    base_url: &BaseUrl,
    docs_path: &DocsPath,
    last_updated_per_file: &HashMap<DocsPath, DateTime<Utc>>,
) -> Result<Vec<Document>, SyncLibraryUseCaseError> {
    let mut documents = Vec::new();

    for (file_path, chunks) in chunks_per_file {
        let last_updated = last_updated_per_file
            .get(file_path)
            .copied()
            .unwrap_or_else(Utc::now);
        for chunk in chunks {
            let document_url = build_document_url(base_url, docs_path, file_path);
            let document = Document::new(
                DocumentIdentifier::from(0i64),
                library_identifier.clone(),
                file_path.clone(),
                chunk.chunk_index,
                chunk.title.clone(),
                chunk.content.clone(),
                document_url,
                chunk.line_start,
                chunk.line_end,
                last_updated,
                chunk.function_signatures.clone(),
                None,
            );
            documents.push(document);
        }
    }

    Ok(documents)
}

async fn build_documents_with_embed(
    chunks_per_file: &[(DocsPath, Vec<Chunk>)],
    library_identifier: &LibraryIdentifier,
    base_url: &BaseUrl,
    docs_path: &DocsPath,
    embedder: &dyn Embedder,
    last_updated_per_file: &HashMap<DocsPath, DateTime<Utc>>,
) -> Result<Vec<Document>, SyncLibraryUseCaseError> {
    let chunk_contents: Vec<&str> = chunks_per_file
        .iter()
        .flat_map(|(_, chunks)| chunks.iter().map(|chunk| chunk.content.as_str()))
        .collect();

    let embeddings = if chunk_contents.is_empty() {
        vec![]
    } else {
        // Soft fallback (LAYER 2): mirror add_library — a mid-sync embed
        // failure degrades the library to FTS5-only (`embedding: None`) instead
        // of aborting the whole multi-library sync. Catches ALL EmbedderError
        // variants, not just Unavailable.
        match embedder.embed_batch(&chunk_contents).await {
            Ok(embeddings) => embeddings,
            Err(error) => {
                eprintln!(
                    "warn: embedding unavailable, indexing without vectors (FTS5-only): {error}"
                );
                Vec::new()
            }
        }
    };

    let mut documents = Vec::new();
    let mut embedding_index = 0;

    for (file_path, chunks) in chunks_per_file {
        let last_updated = last_updated_per_file
            .get(file_path)
            .copied()
            .unwrap_or_else(Utc::now);
        for chunk in chunks {
            let embedding = embeddings.get(embedding_index).cloned();
            embedding_index += 1;

            let document_url = build_document_url(base_url, docs_path, file_path);
            let document = Document::new(
                DocumentIdentifier::from(0i64),
                library_identifier.clone(),
                file_path.clone(),
                chunk.chunk_index,
                chunk.title.clone(),
                chunk.content.clone(),
                document_url,
                chunk.line_start,
                chunk.line_end,
                last_updated,
                chunk.function_signatures.clone(),
                embedding,
            );
            documents.push(document);
        }
    }

    Ok(documents)
}

/// Constructs a `Url` for a document by appending the file path to the base URL.
fn build_document_url(base_url: &BaseUrl, docs_path: &DocsPath, file_path: &DocsPath) -> Url {
    let relative = file_path
        .as_str()
        .strip_prefix(docs_path.as_str())
        .unwrap_or(file_path.as_str())
        .trim_start_matches('/');

    let without_extension = if let Some(position) = relative.rfind('.') {
        &relative[..position]
    } else {
        relative
    };

    let full_url = format!(
        "{}/{}",
        base_url.as_str().trim_end_matches('/'),
        without_extension
    );

    Url::new(&full_url).unwrap_or_else(|_| Url::new(base_url.as_str()).unwrap_or_default())
}

#[cfg(test)]
mod build_documents_with_embed_tests {
    use std::collections::HashMap;

    use async_trait::async_trait;
    use chrono::{DateTime, TimeZone, Utc};
    use polydocs_domain::{
        BaseUrl, Chunk, ChunkContent, DocsPath, Embedder, EmbedderError, Embedding,
        LibraryIdentifier, Title,
    };

    use super::build_documents_with_embed;

    /// Fixed past timestamp standing in for a blame-derived author-time.
    fn blame_time() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2024, 1, 1, 0, 0, 0).unwrap()
    }

    fn last_updated_map(
        chunks_per_file: &[(DocsPath, Vec<Chunk>)],
    ) -> HashMap<DocsPath, DateTime<Utc>> {
        chunks_per_file
            .iter()
            .map(|(file_path, _)| (file_path.clone(), blame_time()))
            .collect()
    }

    /// Hand-rolled `Embedder` stub: no model, no download.
    struct StubEmbedder {
        outcome: StubOutcome,
    }

    enum StubOutcome {
        Succeed,
        Fail(EmbedderError),
    }

    #[async_trait]
    impl Embedder for StubEmbedder {
        async fn embed(&self, _text: &str) -> Result<Embedding, EmbedderError> {
            match &self.outcome {
                StubOutcome::Succeed => Ok(Embedding::new(vec![0.1; 384]).unwrap()),
                StubOutcome::Fail(error) => Err(clone_error(error)),
            }
        }

        async fn embed_batch<'a>(
            &self,
            texts: &[&'a str],
        ) -> Result<Vec<Embedding>, EmbedderError> {
            match &self.outcome {
                StubOutcome::Succeed => Ok(texts
                    .iter()
                    .map(|_| Embedding::new(vec![0.1; 384]).unwrap())
                    .collect()),
                StubOutcome::Fail(error) => Err(clone_error(error)),
            }
        }
    }

    fn clone_error(error: &EmbedderError) -> EmbedderError {
        match error {
            EmbedderError::Unavailable => EmbedderError::Unavailable,
            EmbedderError::InferenceFailed(reason) => {
                EmbedderError::InferenceFailed(reason.clone())
            }
            EmbedderError::DownloadFailed(reason) => EmbedderError::DownloadFailed(reason.clone()),
            EmbedderError::Timeout { seconds } => EmbedderError::Timeout { seconds: *seconds },
            EmbedderError::ModelNotFound { path } => {
                EmbedderError::ModelNotFound { path: path.clone() }
            }
        }
    }

    fn fixtures() -> (
        Vec<(DocsPath, Vec<Chunk>)>,
        LibraryIdentifier,
        BaseUrl,
        DocsPath,
    ) {
        let docs_path = DocsPath::new("docs").unwrap();
        let file_path = DocsPath::new("docs/index.md").unwrap();
        let chunks = vec![Chunk::new(
            0,
            ChunkContent::new("Only chunk content.").unwrap(),
            1,
            5,
            Title::new("Only").unwrap(),
            vec![],
            None,
            false,
        )];
        let chunks_per_file = vec![(file_path, chunks)];
        let library_identifier = LibraryIdentifier::new("tokio").unwrap();
        let base_url = BaseUrl::new("https://example.com/docs").unwrap();
        (chunks_per_file, library_identifier, base_url, docs_path)
    }

    #[tokio::test]
    async fn degrades_to_none_when_embedder_unavailable() {
        let (chunks_per_file, library_identifier, base_url, docs_path) = fixtures();
        let embedder = StubEmbedder {
            outcome: StubOutcome::Fail(EmbedderError::Unavailable),
        };
        let last_updated_per_file = last_updated_map(&chunks_per_file);

        let documents = build_documents_with_embed(
            &chunks_per_file,
            &library_identifier,
            &base_url,
            &docs_path,
            &embedder,
            &last_updated_per_file,
        )
        .await
        .expect("Unavailable must soft-degrade, not abort the sync");

        assert!(
            documents
                .iter()
                .all(|document| document.embedding.is_none()),
            "every Document must have embedding=None when the embedder is unavailable"
        );
    }

    #[tokio::test]
    async fn degrades_to_none_when_inference_fails() {
        let (chunks_per_file, library_identifier, base_url, docs_path) = fixtures();
        let embedder = StubEmbedder {
            outcome: StubOutcome::Fail(EmbedderError::InferenceFailed("transient".to_string())),
        };
        let last_updated_per_file = last_updated_map(&chunks_per_file);

        let documents = build_documents_with_embed(
            &chunks_per_file,
            &library_identifier,
            &base_url,
            &docs_path,
            &embedder,
            &last_updated_per_file,
        )
        .await
        .expect("InferenceFailed must soft-degrade, not abort the sync");

        assert!(
            documents
                .iter()
                .all(|document| document.embedding.is_none()),
            "every Document must have embedding=None when inference fails"
        );
    }

    #[tokio::test]
    async fn writes_embeddings_when_embedder_works() {
        let (chunks_per_file, library_identifier, base_url, docs_path) = fixtures();
        let embedder = StubEmbedder {
            outcome: StubOutcome::Succeed,
        };
        let last_updated_per_file = last_updated_map(&chunks_per_file);

        let documents = build_documents_with_embed(
            &chunks_per_file,
            &library_identifier,
            &base_url,
            &docs_path,
            &embedder,
            &last_updated_per_file,
        )
        .await
        .expect("happy path must succeed");

        assert!(
            documents
                .iter()
                .all(|document| document.embedding.is_some()),
            "every Document must carry an embedding on the happy path"
        );
    }

    #[tokio::test]
    async fn last_updated_comes_from_blame_map_not_index_time() {
        // Same fabricated-Utc::now() site as add_library; assert the sync
        // builders honor the blame-derived map.
        let (chunks_per_file, library_identifier, base_url, docs_path) = fixtures();
        let embedder = StubEmbedder {
            outcome: StubOutcome::Succeed,
        };
        let last_updated_per_file = last_updated_map(&chunks_per_file);

        let documents = build_documents_with_embed(
            &chunks_per_file,
            &library_identifier,
            &base_url,
            &docs_path,
            &embedder,
            &last_updated_per_file,
        )
        .await
        .expect("happy path must succeed");

        assert!(
            documents
                .iter()
                .all(|document| document.last_updated == blame_time()),
            "every synced Document.last_updated must be the blame-derived timestamp"
        );
    }
}

#[cfg(test)]
mod file_last_updated_tests {
    use std::collections::HashMap;
    use std::path::Path;
    use std::sync::Mutex;

    use async_trait::async_trait;
    use chrono::{DateTime, TimeZone, Utc};
    use polydocs_domain::{
        BlameEntry, BlameLineInfo, CommitSha, DocsPath, GitClient, GitClientError,
        LibraryIdentifier,
    };

    use super::file_last_updated;

    fn at(year: i32, month: u32, day: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(year, month, day, 0, 0, 0).unwrap()
    }

    /// Faked `GitClient` for sync (no git2, no network), recording the blame
    /// path and returning configured author-times or a configured error.
    struct FakeGitClient {
        blame_lines: HashMap<String, Vec<(u32, DateTime<Utc>)>>,
        failure: Option<GitClientError>,
        last_blame_path: Mutex<Option<String>>,
    }

    impl FakeGitClient {
        fn with_lines(path: &str, lines: Vec<(u32, DateTime<Utc>)>) -> Self {
            let mut blame_lines = HashMap::new();
            blame_lines.insert(path.to_string(), lines);
            Self {
                blame_lines,
                failure: None,
                last_blame_path: Mutex::new(None),
            }
        }

        fn failing(error: GitClientError) -> Self {
            Self {
                blame_lines: HashMap::new(),
                failure: Some(error),
                last_blame_path: Mutex::new(None),
            }
        }
    }

    fn clone_error(error: &GitClientError) -> GitClientError {
        match error {
            GitClientError::Operation(reason) => GitClientError::Operation(reason.clone()),
            GitClientError::AuthenticationFailed => GitClientError::AuthenticationFailed,
            GitClientError::NotFound => GitClientError::NotFound,
            GitClientError::Timeout { seconds } => GitClientError::Timeout { seconds: *seconds },
        }
    }

    #[async_trait]
    impl GitClient for FakeGitClient {
        async fn blame(
            &self,
            _repo_path: &Path,
            library: &LibraryIdentifier,
            file_path: &DocsPath,
        ) -> Result<BlameEntry, GitClientError> {
            *self.last_blame_path.lock().unwrap() = Some(file_path.as_str().to_string());
            if let Some(error) = &self.failure {
                return Err(clone_error(error));
            }
            let sha = CommitSha::new("abcdef0").unwrap();
            let lines = self
                .blame_lines
                .get(file_path.as_str())
                .cloned()
                .unwrap_or_default();
            let blame_lines = lines
                .into_iter()
                .map(|(number, author_time)| (number, BlameLineInfo::new(sha.clone(), author_time)))
                .collect();
            Ok(BlameEntry::new(
                library.clone(),
                file_path.clone(),
                sha,
                blame_lines,
                Utc::now(),
            ))
        }

        async fn log_commits_behind(
            &self,
            _repo_path: &Path,
            _from_sha: &CommitSha,
            _to_sha: &CommitSha,
            _docs_path: &DocsPath,
        ) -> Result<u64, GitClientError> {
            Ok(0)
        }
    }

    #[tokio::test]
    async fn sync_reconstructs_repo_root_relative_blame_path_and_takes_max() {
        // Guards the highest sync risk: library.docs_path-relative file_path
        // must become repo-root-relative `docs/guide.md` for blame.
        let library = LibraryIdentifier::new("tokio").unwrap();
        let docs_path = DocsPath::new("docs").unwrap();
        let file_path = DocsPath::new("guide.md").unwrap();
        let (t1, t2) = (at(2023, 1, 1), at(2024, 6, 1));
        let client = FakeGitClient::with_lines("docs/guide.md", vec![(1, t1), (2, t2)]);

        let result = file_last_updated(
            &client,
            Path::new("/clone-root/tokio"),
            &library,
            &docs_path,
            &file_path,
            at(2099, 1, 1),
        )
        .await;

        assert_eq!(result, t2, "sync must fold to the MAX author-time");
        assert_eq!(
            client.last_blame_path.lock().unwrap().clone().as_deref(),
            Some("docs/guide.md"),
            "sync blame path must be repo-root-relative"
        );
    }

    #[tokio::test]
    async fn sync_blame_failure_soft_degrades_to_fallback() {
        // A blame error mid-sync must not abort: fall back to the index time.
        let library = LibraryIdentifier::new("tokio").unwrap();
        let docs_path = DocsPath::new("docs").unwrap();
        let file_path = DocsPath::new("guide.md").unwrap();
        let fallback = at(2099, 1, 1);
        let client = FakeGitClient::failing(GitClientError::Operation("boom".to_string()));

        let result = file_last_updated(
            &client,
            Path::new("/clone-root/tokio"),
            &library,
            &docs_path,
            &file_path,
            fallback,
        )
        .await;

        assert_eq!(
            result, fallback,
            "a blame error must soft-degrade to the fallback, not panic"
        );
    }
}

#[cfg(test)]
mod collect_and_parse_files_tests {
    use async_trait::async_trait;
    use polydocs_domain::{DocsPath, ParsedDocument, Parser, ParserError, ParserRegistry};

    use super::{collect_and_parse_files, decode_utf8_text};

    /// Trivial `Parser` stub returning an empty `ParsedDocument` on success.
    struct StubParser;

    #[async_trait]
    impl Parser for StubParser {
        async fn parse(
            &self,
            _content: &str,
            _path: &DocsPath,
        ) -> Result<ParsedDocument, ParserError> {
            Ok(ParsedDocument {
                title: None,
                headings: vec![],
                plain_text: String::new(),
                code_blocks: vec![],
                function_signatures: vec![],
            })
        }

        fn supported_extension(&self) -> &str {
            "md"
        }
    }

    struct StubRegistry {
        parser: StubParser,
    }

    impl ParserRegistry for StubRegistry {
        fn get_parser<'a>(&'a self, extension: &str) -> Option<&'a dyn Parser> {
            if extension == "md" {
                Some(&self.parser)
            } else {
                None
            }
        }

        fn supported_extensions(&self) -> Vec<&'static str> {
            vec!["md"]
        }
    }

    #[test]
    fn decode_utf8_text_accepts_utf8_and_rejects_binary() {
        assert!(decode_utf8_text(b"hello").is_some());
        assert!(decode_utf8_text(b"a\x00b").is_none());
        assert!(decode_utf8_text(&[0xff, 0xfe]).is_none());
    }

    #[tokio::test]
    async fn oversized_and_binary_files_are_skipped_and_counted() {
        let temp_dir = tempfile::TempDir::new().expect("create temp dir");
        let docs_dir = temp_dir.path().join("docs");
        std::fs::create_dir_all(&docs_dir).expect("create docs dir");

        std::fs::write(docs_dir.join("guide.md"), b"# Guide\n\nvalid\n").expect("write guide.md");
        std::fs::write(docs_dir.join("huge.md"), vec![b'a'; 6 * 1024 * 1024])
            .expect("write huge.md");
        std::fs::write(docs_dir.join("logo.md"), b"\x00\xff").expect("write logo.md");

        let registry = StubRegistry { parser: StubParser };
        let extensions = vec!["md".to_string()];

        let (parsed, skipped) = collect_and_parse_files(&docs_dir, &extensions, &registry)
            .await
            .expect("sync collect must soft-degrade, not abort");

        assert_eq!(parsed.len(), 1, "only the valid guide.md is indexed");
        assert_eq!(skipped, 2, "oversized + binary = 2 skips reported");
    }
}
