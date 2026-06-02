use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use polydocs_domain::{
    BaseUrl, Chunk, Chunker, ChunkingService, Cloner, DocStore, DocsPath, Document,
    DocumentIdentifier, Embedder, Library, LibraryIdentifier, LibraryName, ParsedDocument,
    ParserError, ParserRegistry, Preset, PresetRegistry, UnitOfWork, UnitOfWorkRepositories, Url,
};

use crate::dto::{AddLibraryInput, AddLibraryOutput};
use crate::error::AddLibraryUseCaseError;

/// DD-102: Preset-driven library indexing use case (UC-002).
///
/// Resolves configuration from the preset registry, clones the repository with
/// sparse checkout, parses every docs file, chunks and embeds the content, then
/// persists everything in a single UoW transaction.
pub struct AddLibraryUseCase<UoW, ClonePort, ParserReg, EmbedPort, DocStorePort>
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
    chunking_service: ChunkingService,
    clone_root: PathBuf,
}

impl<UoW, ClonePort, ParserReg, EmbedPort, DocStorePort>
    AddLibraryUseCase<UoW, ClonePort, ParserReg, EmbedPort, DocStorePort>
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
    ) -> Self {
        Self {
            unit_of_work,
            cloner,
            parser_registry,
            embedder,
            doc_store,
            chunking_service: ChunkingService::default(),
            clone_root,
        }
    }

    /// Execute the preset-driven add-library pipeline.
    ///
    /// # Errors
    ///
    /// - `PresetNotFound` when `input.preset_name` does not match any registered preset.
    /// - `AlreadyExists` when the library is already indexed.
    /// - `Validation` when `input.preset_name` is `None` (URL mode must use `AddLibraryManualUseCase`).
    /// - `Clone` / `Parse` / `Write` / `Transaction` for pipeline failures.
    pub async fn execute(
        &self,
        input: AddLibraryInput,
        preset_registry: &dyn PresetRegistry,
    ) -> Result<AddLibraryOutput, AddLibraryUseCaseError> {
        let start = Instant::now();

        let preset_name = input.preset_name.as_deref().ok_or_else(|| {
            AddLibraryUseCaseError::Validation {
                reason: "preset_name is required for AddLibraryUseCase; use AddLibraryManualUseCase for URL-based indexing".to_string(),
            }
        })?;

        let preset = preset_registry.get(preset_name).ok_or_else(|| {
            AddLibraryUseCaseError::PresetNotFound {
                name: preset_name.to_string(),
            }
        })?;

        let library_identifier = build_library_identifier_from_preset(preset)?;
        let library_name = preset.name.clone();

        // Check if already indexed
        let existing = self
            .doc_store
            .get_library(&library_identifier)
            .await
            .map_err(|error| AddLibraryUseCaseError::Validation {
                reason: format!("failed to query existing library: {error}"),
            })?;

        if existing.is_some() {
            return Err(AddLibraryUseCaseError::AlreadyExists {
                identifier: library_identifier.as_str().to_string(),
            });
        }

        // Resolve configuration: input overrides take precedence over preset defaults.
        let repo_url = preset.repo.clone();
        let branch = input
            .branch
            .as_deref()
            .unwrap_or(&preset.branch)
            .to_string();
        let docs_path = if let Some(raw) = input.docs_path.as_deref() {
            DocsPath::new(raw).map_err(|error| AddLibraryUseCaseError::Validation {
                reason: format!("invalid docs_path: {error}"),
            })?
        } else {
            preset.docs_path.clone()
        };
        let base_url = if let Some(raw) = input.base_url.as_deref() {
            BaseUrl::new(raw).map_err(|error| AddLibraryUseCaseError::Validation {
                reason: format!("invalid base_url: {error}"),
            })?
        } else {
            preset.base_url.clone()
        };

        let extensions: Vec<String> = input
            .extensions
            .clone()
            .unwrap_or_else(|| preset.extensions.clone());

        // Stage 1: Clone (sparse checkout)
        let dest = self.clone_root.join(library_identifier.as_str());
        let head_sha = self
            .cloner
            .clone_sparse(&repo_url, &branch, &docs_path, &dest)
            .await?;

        // Stage 2 & 3: Parse + Chunk
        let docs_dir = dest.join(docs_path.as_str());
        let parsed_files =
            collect_and_parse_files(&docs_dir, &extensions, self.parser_registry.as_ref()).await?;

        let chunks_per_file: Vec<(DocsPath, Vec<Chunk>)> = parsed_files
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

        // Stage 4: Embed (batch)
        let documents = if input.no_embed {
            build_documents_without_embed(
                &chunks_per_file,
                &library_identifier,
                &base_url,
                &docs_path,
            )?
        } else {
            build_documents_with_embed(
                &chunks_per_file,
                &library_identifier,
                &base_url,
                &docs_path,
                self.embedder.as_ref(),
            )
            .await?
        };

        let indexed_doc_count = documents.len() as u64;

        // Stage 5: Write (UoW transaction)
        let library = Library::new(
            library_identifier.clone(),
            library_name,
            repo_url,
            branch,
            docs_path,
            base_url,
        );
        let mut library_with_sha = library;
        library_with_sha.update_synced_sha(head_sha, chrono::Utc::now());

        // Capture the identifier string before moving `library_identifier` into the closure.
        let library_identifier_string = library_identifier.as_str().to_string();

        self.unit_of_work
            .execute(Box::new(move |repos| {
                Box::pin(async move {
                    repos
                        .doc_store()
                        .upsert_library(&library_with_sha)
                        .await
                        .map_err(|error| {
                            polydocs_domain::UnitOfWorkError::Operation(error.to_string())
                        })?;
                    repos
                        .writer()
                        .write_documents(&library_identifier, &documents)
                        .await
                        .map_err(|error| {
                            polydocs_domain::UnitOfWorkError::Operation(error.to_string())
                        })?;
                    Ok(())
                })
            }))
            .await?;

        let elapsed_ms = start.elapsed().as_millis() as u64;

        Ok(AddLibraryOutput {
            library_identifier: library_identifier_string,
            indexed_doc_count,
            elapsed_ms,
        })
    }
}

/// DD-103: URL-driven library indexing use case with trust check (UC-002 / UC-003).
///
/// Requires `input.url` to be set. When the origin is not in the preset
/// allowlist the caller must pass `is_trusted = true` (obtained via interactive
/// confirmation) or supply `ci_mode = true` to fail fast with
/// `AddLibraryUseCaseError::UntrustedOrigin`.
pub struct AddLibraryManualUseCase<UoW, ClonePort, ParserReg, EmbedPort, DocStorePort>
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
    chunking_service: ChunkingService,
    clone_root: PathBuf,
}

impl<UoW, ClonePort, ParserReg, EmbedPort, DocStorePort>
    AddLibraryManualUseCase<UoW, ClonePort, ParserReg, EmbedPort, DocStorePort>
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
    ) -> Self {
        Self {
            unit_of_work,
            cloner,
            parser_registry,
            embedder,
            doc_store,
            chunking_service: ChunkingService::default(),
            clone_root,
        }
    }

    /// Execute the manual (URL-driven) add-library pipeline.
    ///
    /// # Arguments
    ///
    /// * `input` – Input DTO; `input.url` is required.
    /// * `preset_registry` – Used only to determine whether the origin is trusted.
    /// * `is_trusted` – Set to `true` when the user has interactively approved an
    ///   untrusted origin. Ignored when the origin is already trusted.
    /// * `ci_mode` – When `true`, an untrusted origin causes immediate failure
    ///   instead of waiting for interactive approval.
    ///
    /// # Errors
    ///
    /// - `Validation` when `input.url` is missing or malformed.
    /// - `UntrustedOrigin` when the origin is not trusted and either `ci_mode`
    ///   is `true` or `is_trusted` is `false`.
    /// - `AlreadyExists` when the library is already indexed.
    /// - `Clone` / `Parse` / `Write` / `Transaction` for pipeline failures.
    pub async fn execute(
        &self,
        input: AddLibraryInput,
        preset_registry: &dyn PresetRegistry,
        is_trusted: bool,
        ci_mode: bool,
    ) -> Result<AddLibraryOutput, AddLibraryUseCaseError> {
        let start = Instant::now();

        let raw_url = input
            .url
            .as_deref()
            .ok_or_else(|| AddLibraryUseCaseError::Validation {
                reason: "url is required for AddLibraryManualUseCase".to_string(),
            })?;

        let repo_url =
            BaseUrl::new(raw_url).map_err(|error| AddLibraryUseCaseError::Validation {
                reason: format!("invalid repository URL: {error}"),
            })?;

        // Trust check (REQ-011)
        if !preset_registry.is_trusted_origin(repo_url.as_str()) && (ci_mode || !is_trusted) {
            return Err(AddLibraryUseCaseError::UntrustedOrigin {
                url: repo_url.as_str().to_string(),
            });
        }
        // Interactive approval granted — continue.

        let branch = input.branch.clone().unwrap_or_else(|| "main".to_string());

        let docs_path = if let Some(raw) = input.docs_path.as_deref() {
            DocsPath::new(raw).map_err(|error| AddLibraryUseCaseError::Validation {
                reason: format!("invalid docs_path: {error}"),
            })?
        } else {
            DocsPath::new("docs").map_err(|error| AddLibraryUseCaseError::Validation {
                reason: format!("invalid default docs_path: {error}"),
            })?
        };

        let base_url = if let Some(raw) = input.base_url.as_deref() {
            BaseUrl::new(raw).map_err(|error| AddLibraryUseCaseError::Validation {
                reason: format!("invalid base_url: {error}"),
            })?
        } else {
            repo_url.clone()
        };

        let extensions: Vec<String> = input
            .extensions
            .clone()
            .unwrap_or_else(|| vec!["md".to_string(), "mdx".to_string()]);

        // Use explicit identifier if provided; otherwise derive from URL.
        let library_identifier = if let Some(ref explicit) = input.library_identifier {
            LibraryIdentifier::new(explicit).map_err(|error| {
                AddLibraryUseCaseError::Validation {
                    reason: format!("invalid library identifier: {error}"),
                }
            })?
        } else {
            derive_identifier_from_url(repo_url.as_str())?
        };
        let library_name = LibraryName::new(library_identifier.as_str()).map_err(|error| {
            AddLibraryUseCaseError::Validation {
                reason: format!("cannot derive library name: {error}"),
            }
        })?;

        // Check if already indexed
        let existing = self
            .doc_store
            .get_library(&library_identifier)
            .await
            .map_err(|error| AddLibraryUseCaseError::Validation {
                reason: format!("failed to query existing library: {error}"),
            })?;

        if existing.is_some() {
            return Err(AddLibraryUseCaseError::AlreadyExists {
                identifier: library_identifier.as_str().to_string(),
            });
        }

        // Stage 1: Clone
        let dest = self.clone_root.join(library_identifier.as_str());
        let head_sha = self
            .cloner
            .clone_sparse(&repo_url, &branch, &docs_path, &dest)
            .await?;

        // Stage 2 & 3: Parse + Chunk
        let docs_dir = dest.join(docs_path.as_str());
        let parsed_files =
            collect_and_parse_files(&docs_dir, &extensions, self.parser_registry.as_ref()).await?;

        let chunks_per_file: Vec<(DocsPath, Vec<Chunk>)> = parsed_files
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

        // Stage 4: Embed
        let documents = if input.no_embed {
            build_documents_without_embed(
                &chunks_per_file,
                &library_identifier,
                &base_url,
                &docs_path,
            )?
        } else {
            build_documents_with_embed(
                &chunks_per_file,
                &library_identifier,
                &base_url,
                &docs_path,
                self.embedder.as_ref(),
            )
            .await?
        };

        let indexed_doc_count = documents.len() as u64;

        // Stage 5: Write (UoW transaction)
        let library = Library::new(
            library_identifier.clone(),
            library_name,
            repo_url,
            branch,
            docs_path,
            base_url,
        );
        let mut library_with_sha = library;
        library_with_sha.update_synced_sha(head_sha, chrono::Utc::now());

        // Capture the identifier string before moving `library_identifier` into the closure.
        let library_identifier_string = library_identifier.as_str().to_string();

        self.unit_of_work
            .execute(Box::new(move |repos| {
                Box::pin(async move {
                    repos
                        .doc_store()
                        .upsert_library(&library_with_sha)
                        .await
                        .map_err(|error| {
                            polydocs_domain::UnitOfWorkError::Operation(error.to_string())
                        })?;
                    repos
                        .writer()
                        .write_documents(&library_identifier, &documents)
                        .await
                        .map_err(|error| {
                            polydocs_domain::UnitOfWorkError::Operation(error.to_string())
                        })?;
                    Ok(())
                })
            }))
            .await?;

        let elapsed_ms = start.elapsed().as_millis() as u64;

        Ok(AddLibraryOutput {
            library_identifier: library_identifier_string,
            indexed_doc_count,
            elapsed_ms,
        })
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Shared helpers
// ─────────────────────────────────────────────────────────────────────────────

/// Derives a `LibraryIdentifier` from the preset's identifier field.
fn build_library_identifier_from_preset(
    preset: &Preset,
) -> Result<LibraryIdentifier, AddLibraryUseCaseError> {
    LibraryIdentifier::new(preset.identifier.as_str()).map_err(|error| {
        AddLibraryUseCaseError::Validation {
            reason: format!("cannot derive library identifier from preset: {error}"),
        }
    })
}

/// Derives a kebab-case `LibraryIdentifier` from the last segment of the
/// repository URL path (e.g. `https://github.com/vercel/next.js` → `next-js`).
fn derive_identifier_from_url(url: &str) -> Result<LibraryIdentifier, AddLibraryUseCaseError> {
    let last_segment = url
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or_default();

    // Replace non-identifier characters with hyphens and lowercase.
    let normalized: String = last_segment
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();

    // Remove leading/trailing hyphens and collapse runs.
    let cleaned: String = normalized
        .split('-')
        .filter(|segment| !segment.is_empty())
        .collect::<Vec<_>>()
        .join("-");

    // Ensure the identifier starts with a lowercase ASCII letter.
    let final_identifier = if cleaned
        .chars()
        .next()
        .map(|character| character.is_ascii_digit())
        .unwrap_or(true)
    {
        format!("lib-{cleaned}")
    } else {
        cleaned
    };

    LibraryIdentifier::new(&final_identifier).map_err(|error| AddLibraryUseCaseError::Validation {
        reason: format!("cannot derive library identifier from URL '{url}': {error}"),
    })
}

/// Walks `docs_dir`, filters by `extensions`, and parses each file using the
/// registry. Returns `(DocsPath, ParsedDocument)` pairs.
async fn collect_and_parse_files(
    docs_dir: &std::path::Path,
    extensions: &[String],
    parser_registry: &dyn ParserRegistry,
) -> Result<Vec<(DocsPath, ParsedDocument)>, AddLibraryUseCaseError> {
    let mut results = Vec::new();

    let entries = collect_files_recursive(docs_dir, extensions);

    for entry_path in entries {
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

        let docs_path =
            DocsPath::new(&relative_path).map_err(|error| AddLibraryUseCaseError::Validation {
                reason: format!("invalid path '{relative_path}': {error}"),
            })?;

        let content = std::fs::read_to_string(&entry_path).map_err(|error| {
            AddLibraryUseCaseError::Validation {
                reason: format!("cannot read file '{}': {error}", entry_path.display()),
            }
        })?;

        let parsed = parser
            .parse(&content, &docs_path)
            .await
            .map_err(|error: ParserError| AddLibraryUseCaseError::Parse(error))?;

        results.push((docs_path, parsed));
    }

    Ok(results)
}

/// Recursively collects files under `root` whose extension matches any in `extensions`.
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

/// Builds `Document` entities from pre-chunked files **without** embeddings.
fn build_documents_without_embed(
    chunks_per_file: &[(DocsPath, Vec<Chunk>)],
    library_identifier: &LibraryIdentifier,
    base_url: &BaseUrl,
    docs_path: &DocsPath,
) -> Result<Vec<Document>, AddLibraryUseCaseError> {
    let mut documents = Vec::new();
    let mut sequential_identifier: i64 = 1;

    for (file_path, chunks) in chunks_per_file {
        for chunk in chunks {
            let document_url = build_document_url(base_url, docs_path, file_path);
            let document = Document::new(
                DocumentIdentifier::from(sequential_identifier),
                library_identifier.clone(),
                file_path.clone(),
                chunk.chunk_index,
                chunk.title.clone(),
                chunk.content.clone(),
                document_url,
                chunk.line_start,
                chunk.line_end,
                chrono::Utc::now(),
                chunk.function_signatures.clone(),
                None,
            );
            documents.push(document);
            sequential_identifier += 1;
        }
    }

    Ok(documents)
}

/// Builds `Document` entities from pre-chunked files **with** embeddings via
/// `Embedder::embed_batch`.
async fn build_documents_with_embed(
    chunks_per_file: &[(DocsPath, Vec<Chunk>)],
    library_identifier: &LibraryIdentifier,
    base_url: &BaseUrl,
    docs_path: &DocsPath,
    embedder: &dyn Embedder,
) -> Result<Vec<Document>, AddLibraryUseCaseError> {
    // Collect all chunk contents for a single embed_batch call.
    let chunk_contents: Vec<&str> = chunks_per_file
        .iter()
        .flat_map(|(_, chunks)| chunks.iter().map(|chunk| chunk.content.as_str()))
        .collect();

    let embeddings = if chunk_contents.is_empty() {
        vec![]
    } else {
        // Soft fallback (LAYER 2): an embed failure must NOT abort indexing.
        // Any `EmbedderError` variant (Unavailable from NullEmbedder, plus
        // InferenceFailed/DownloadFailed/Timeout/ModelNotFound from a
        // partially-broken Candle) degrades to an empty embeddings vec. The
        // per-chunk `embeddings.get(index).cloned()` below then yields `None`
        // for every chunk, so each Document is persisted with
        // `embedding: None` (writer DELETEs the documents_vec row) and the
        // FTS5 index is still written. `add` therefore returns Ok (exit 0).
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
    let mut sequential_identifier: i64 = 1;
    let mut embedding_index = 0;

    for (file_path, chunks) in chunks_per_file {
        for chunk in chunks {
            let embedding = embeddings.get(embedding_index).cloned();
            embedding_index += 1;

            let document_url = build_document_url(base_url, docs_path, file_path);
            let document = Document::new(
                DocumentIdentifier::from(sequential_identifier),
                library_identifier.clone(),
                file_path.clone(),
                chunk.chunk_index,
                chunk.title.clone(),
                chunk.content.clone(),
                document_url,
                chunk.line_start,
                chunk.line_end,
                chrono::Utc::now(),
                chunk.function_signatures.clone(),
                embedding,
            );
            documents.push(document);
            sequential_identifier += 1;
        }
    }

    Ok(documents)
}

/// Constructs a `Url` value object for a document by appending the file path
/// (relative to the docs root) to the library base URL.
fn build_document_url(base_url: &BaseUrl, docs_path: &DocsPath, file_path: &DocsPath) -> Url {
    // Strip the docs prefix from the file path if it starts with it.
    let relative = file_path
        .as_str()
        .strip_prefix(docs_path.as_str())
        .unwrap_or(file_path.as_str())
        .trim_start_matches('/');

    // Remove the file extension to create a clean URL.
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

    // Fall back to the base URL if we cannot build a valid URL.
    Url::new(&full_url).unwrap_or_else(|_| Url::new(base_url.as_str()).unwrap_or_default())
}

#[cfg(test)]
mod build_documents_with_embed_tests {
    use async_trait::async_trait;
    use polydocs_domain::{
        BaseUrl, Chunk, ChunkContent, DocsPath, Embedder, EmbedderError, Embedding,
        LibraryIdentifier, Title,
    };

    use super::build_documents_with_embed;

    /// Hand-rolled `Embedder` stub: no model, no download. Returns either a
    /// fixed 384-dim vector per input or a configured `EmbedderError`.
    struct StubEmbedder {
        outcome: StubOutcome,
    }

    enum StubOutcome {
        /// `embed_batch` returns one valid 384-dim embedding per input.
        Succeed,
        /// `embed_batch` returns the given error for every call.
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
        let chunks = vec![
            Chunk::new(
                0,
                ChunkContent::new("First chunk content.").unwrap(),
                1,
                5,
                Title::new("First").unwrap(),
                vec![],
            ),
            Chunk::new(
                1,
                ChunkContent::new("Second chunk content.").unwrap(),
                6,
                10,
                Title::new("Second").unwrap(),
                vec![],
            ),
        ];
        let chunks_per_file = vec![(file_path, chunks)];
        let library_identifier = LibraryIdentifier::new("tokio").unwrap();
        let base_url = BaseUrl::new("https://example.com/docs").unwrap();
        (chunks_per_file, library_identifier, base_url, docs_path)
    }

    #[tokio::test]
    async fn writes_embeddings_when_embedder_works() {
        let (chunks_per_file, library_identifier, base_url, docs_path) = fixtures();
        let embedder = StubEmbedder {
            outcome: StubOutcome::Succeed,
        };

        let documents = build_documents_with_embed(
            &chunks_per_file,
            &library_identifier,
            &base_url,
            &docs_path,
            &embedder,
        )
        .await
        .expect("happy path must succeed");

        assert_eq!(documents.len(), 2);
        assert!(
            documents
                .iter()
                .all(|document| document.embedding.is_some()),
            "every Document must carry an embedding on the happy path"
        );
    }

    #[tokio::test]
    async fn degrades_to_none_when_embedder_unavailable() {
        // Regression guard for the exit-64 fix: an Unavailable error must NOT
        // escape as AddLibraryUseCaseError::Validation.
        let (chunks_per_file, library_identifier, base_url, docs_path) = fixtures();
        let embedder = StubEmbedder {
            outcome: StubOutcome::Fail(EmbedderError::Unavailable),
        };

        let documents = build_documents_with_embed(
            &chunks_per_file,
            &library_identifier,
            &base_url,
            &docs_path,
            &embedder,
        )
        .await
        .expect("Unavailable must soft-degrade, not error");

        assert_eq!(documents.len(), 2);
        assert!(
            documents
                .iter()
                .all(|document| document.embedding.is_none()),
            "every Document must have embedding=None when the embedder is unavailable"
        );
    }

    #[tokio::test]
    async fn degrades_to_none_when_inference_fails() {
        // The fallback must catch ALL variants, not just Unavailable.
        let (chunks_per_file, library_identifier, base_url, docs_path) = fixtures();
        let embedder = StubEmbedder {
            outcome: StubOutcome::Fail(EmbedderError::InferenceFailed("OOM".to_string())),
        };

        let documents = build_documents_with_embed(
            &chunks_per_file,
            &library_identifier,
            &base_url,
            &docs_path,
            &embedder,
        )
        .await
        .expect("InferenceFailed must soft-degrade, not error");

        assert_eq!(documents.len(), 2);
        assert!(
            documents
                .iter()
                .all(|document| document.embedding.is_none()),
            "every Document must have embedding=None when inference fails"
        );
    }
}
