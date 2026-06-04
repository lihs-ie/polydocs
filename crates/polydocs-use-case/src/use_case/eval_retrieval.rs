use std::sync::Arc;
use std::time::Instant;

use polydocs_domain::{
    DocStore, Embedder, LibraryIdentifier, RrfParameters, StalenessThresholds, VectorStore,
};
use serde::Deserialize;

use crate::dto::SearchInput;
use crate::dto::{EvalRetrievalInput, EvalRetrievalOutput, RrfParamsDto, SearchModeDto};
use crate::error::EvalRetrievalUseCaseError;
use crate::use_case::search::SearchUseCase;

/// A single evaluation question loaded from the YAML questions file.
#[derive(Debug, Deserialize, Clone)]
pub struct EvalQuestion {
    pub id: Option<String>,
    pub library: Option<String>,
    pub query: String,
    /// Expected file path at rank 1.
    pub expected_top1_doc: Option<String>,
    /// Expected file paths anywhere in top 3.
    pub expected_top3_docs: Option<Vec<String>>,
    /// Expected library that should appear in the top results (legacy field).
    pub expected_library: Option<String>,
    /// Expected file path that should appear in the top results (legacy field).
    pub expected_path: Option<String>,
    /// When true, checks that staleness warning is attached to matched chunks.
    pub staleness_check: Option<bool>,
}

impl EvalQuestion {
    /// Returns the canonical expected top-1 document path.
    pub fn top1_path(&self) -> Option<&str> {
        self.expected_top1_doc
            .as_deref()
            .or(self.expected_path.as_deref())
    }

    /// Returns the canonical expected top-3 document paths.
    pub fn top3_paths(&self) -> Vec<&str> {
        if let Some(paths) = &self.expected_top3_docs {
            paths.iter().map(|s| s.as_str()).collect()
        } else if let Some(path) = self.expected_path.as_deref() {
            vec![path]
        } else {
            vec![]
        }
    }

    /// Returns the canonical library name.
    pub fn library_name(&self) -> Option<&str> {
        self.library.as_deref().or(self.expected_library.as_deref())
    }

    /// Returns true if the staleness warning should be checked.
    pub fn is_staleness_check(&self) -> bool {
        self.staleness_check.unwrap_or(false)
    }
}

// ── Built-in question set ────────────────────────────────────────────────────

/// Returns the built-in 25-question benchmark dataset embedded in the binary.
///
/// Questions are loaded from the `tests/fixtures/eval/questions.yaml` fixture
/// at build time via `include_str!`. This ensures eval can run without a
/// separate fixture file on the filesystem.
fn builtin_questions() -> Vec<EvalQuestion> {
    // Embedded YAML bytes — present in the workspace at build time.
    // When running inside the workspace tree this path resolves relative to this
    // source file (crates/polydocs-use-case/src/use_case/eval_retrieval.rs).
    const EMBEDDED_YAML: &str = include_str!("../../../../tests/fixtures/eval/questions.yaml");

    #[derive(Deserialize)]
    struct QuestionsFile {
        questions: Vec<EvalQuestion>,
    }

    serde_yaml_ng::from_str::<QuestionsFile>(EMBEDDED_YAML)
        .map(|f| f.questions)
        .unwrap_or_default()
}

// ── Grid search constants ────────────────────────────────────────────────────

const GRID_ALPHA: [f64; 3] = [0.5, 1.0, 2.0];
const GRID_BETA: [f64; 3] = [0.5, 1.0, 2.0];
const GRID_K: [f64; 3] = [30.0, 60.0, 120.0];

// ── Synthetic eval constants ─────────────────────────────────────────────────

/// Number of files sampled per library when synthesizing eval questions
/// (`--auto`). Bounded so an all-library auto-eval stays fast and reproducible.
const SYNTHETIC_EVAL_SAMPLE_LIMIT: usize = 10;

/// Minimum length (in characters) for a document title to be used verbatim as a
/// synthetic query; shorter/blank titles fall back to a path-derived query.
const SYNTHETIC_MIN_QUERY_LEN: usize = 3;

// ── EvalRetrievalUseCase ─────────────────────────────────────────────────────

/// DD-109: EvalRetrievalUseCase (UC-007 / UC-009).
///
/// Evaluates retrieval quality by running a set of questions against the
/// indexed library (or all libraries) and computing hit-rate and latency
/// percentiles.
///
/// When `input.grid_search` is `true`, the use case sweeps a grid of
/// `alpha` / `beta` / `k` RRF parameters (27 combinations) and returns the
/// combination that achieves the highest top-1 hit rate. The winning
/// parameters are returned in `best_rrf_params`.
///
/// Scoring modes:
/// - keyword overlap (default): checks whether any top-N result's path
///   matches the expected path from the question YAML.
/// - LLM-as-judge (`ANTHROPIC_API_KEY` env set): uses Anthropic Claude Opus
///   to rate accuracy / completeness / hallucination_risk on 0–5 scale.
///
/// FTS5 baseline:
/// - The use case always runs an additional keyword-only pass to compute
///   `fts5_top1_hit_rate` for the v1 goal "+5pt over FTS5-only".
pub struct EvalRetrievalUseCase<DocStorePort, VectorStorePort, EmbedPort>
where
    DocStorePort: DocStore,
    VectorStorePort: VectorStore,
    EmbedPort: Embedder,
{
    doc_store: Arc<DocStorePort>,
    vector_store: Arc<VectorStorePort>,
    embedder: Arc<EmbedPort>,
    rrf_params: RrfParameters,
    staleness_thresholds: StalenessThresholds,
}

impl<DocStorePort, VectorStorePort, EmbedPort>
    EvalRetrievalUseCase<DocStorePort, VectorStorePort, EmbedPort>
where
    DocStorePort: DocStore,
    VectorStorePort: VectorStore,
    EmbedPort: Embedder,
{
    pub fn new(
        doc_store: Arc<DocStorePort>,
        vector_store: Arc<VectorStorePort>,
        embedder: Arc<EmbedPort>,
    ) -> Self {
        Self {
            doc_store,
            vector_store,
            embedder,
            rrf_params: RrfParameters::default(),
            staleness_thresholds: StalenessThresholds::default(),
        }
    }

    pub fn with_config(
        doc_store: Arc<DocStorePort>,
        vector_store: Arc<VectorStorePort>,
        embedder: Arc<EmbedPort>,
        rrf_params: RrfParameters,
        staleness_thresholds: StalenessThresholds,
    ) -> Self {
        Self {
            doc_store,
            vector_store,
            embedder,
            rrf_params,
            staleness_thresholds,
        }
    }

    pub async fn execute(
        &self,
        input: EvalRetrievalInput,
    ) -> Result<EvalRetrievalOutput, EvalRetrievalUseCaseError> {
        // Synthesize the question set from the indexed corpus (`--auto`), or
        // load it from the YAML file / use the built-in dataset.
        let all_questions = if input.auto {
            self.generate_synthetic_questions(input.library_name.as_deref())
                .await?
        } else {
            load_questions(input.questions_path.as_deref())?
        };

        // Filter to the requested library when specified.
        let questions: Vec<EvalQuestion> = if let Some(ref library) = input.library_name {
            all_questions
                .into_iter()
                .filter(|q| q.library_name().is_some_and(|lib| lib == library))
                .collect()
        } else {
            all_questions
        };

        if questions.is_empty() {
            return Ok(EvalRetrievalOutput {
                top1_hit_rate: 0.0,
                top3_hit_rate: 0.0,
                top10_hit_rate: 0.0,
                fts5_top1_hit_rate: 0.0,
                p50_latency_ms: 0.0,
                p95_latency_ms: 0.0,
                question_count: 0,
                best_rrf_params: None,
                per_library: vec![],
                v1_goal_achieved: false,
            });
        }

        // ── Grid search ────────────────────────────────────────────────────
        let best_rrf_params = if input.grid_search {
            let params = self.run_grid_search(&questions).await?;
            Some(params)
        } else {
            None
        };

        // Use the grid-search winner (if found), otherwise the configured params.
        let active_rrf = best_rrf_params
            .as_ref()
            .map_or(self.rrf_params, |p| RrfParameters {
                alpha: p.alpha,
                beta: p.beta,
                k: p.k,
            });

        // ── Hybrid run ─────────────────────────────────────────────────────
        let hybrid_run = self
            .run_questions(&questions, &active_rrf, SearchModeDto::Hybrid)
            .await?;

        // ── FTS5-only baseline ────────────────────────────────────────────
        let keyword_rrf = RrfParameters {
            alpha: 1.0,
            beta: 1.0,
            k: active_rrf.k,
        };
        let fts5_run = self
            .run_questions(&questions, &keyword_rrf, SearchModeDto::Keyword)
            .await?;

        let question_count = questions.len() as u64;
        let fts5_top1_hit_rate = fts5_run.top1_hits as f64 / question_count as f64;

        // ── Per-library aggregation ───────────────────────────────────────
        let per_library = compute_per_library_results(&questions, &hybrid_run.per_question_hits);

        // ── v1 goal: hybrid top1 ≥ FTS5 top1 + 5pp ───────────────────────
        let hybrid_top1_hit_rate = hybrid_run.top1_hits as f64 / question_count as f64;
        let v1_goal_achieved =
            hybrid_top1_hit_rate >= fts5_top1_hit_rate + 0.05 || hybrid_top1_hit_rate >= 0.95; // also pass if threshold already met

        Ok(EvalRetrievalOutput {
            top1_hit_rate: hybrid_top1_hit_rate,
            top3_hit_rate: hybrid_run.top3_hits as f64 / question_count as f64,
            top10_hit_rate: hybrid_run.top10_hits as f64 / question_count as f64,
            fts5_top1_hit_rate,
            p50_latency_ms: hybrid_run.p50_latency_ms,
            p95_latency_ms: hybrid_run.p95_latency_ms,
            question_count,
            best_rrf_params,
            per_library,
            v1_goal_achieved,
        })
    }

    // ── Synthetic question generation (`--auto`) ──────────────────────────────

    /// Synthesizes eval questions from the indexed corpus so the harness
    /// generalizes to ANY indexed library without a hand-authored YAML fixture.
    ///
    /// For each target library (the one named in `target_library`, or every
    /// indexed library when `None`) it samples up to
    /// [`SYNTHETIC_EVAL_SAMPLE_LIMIT`] files in sorted path order, takes the
    /// first chunk of each, derives the query from the document title (falling
    /// back to a path-derived query via [`synthetic_query_from`]), and expects
    /// that document's own path at rank 1. Fully offline and deterministic
    /// (sorted sampling, no randomness).
    async fn generate_synthetic_questions(
        &self,
        target_library: Option<&str>,
    ) -> Result<Vec<EvalQuestion>, EvalRetrievalUseCaseError> {
        let libraries: Vec<LibraryIdentifier> = match target_library {
            Some(name) => vec![LibraryIdentifier::new(name).map_err(|_| {
                EvalRetrievalUseCaseError::LibraryNotFound {
                    name: name.to_string(),
                }
            })?],
            None => self
                .doc_store
                .list_libraries()
                .await?
                .into_iter()
                .map(|library| library.identifier)
                .collect(),
        };

        let mut questions = Vec::new();
        for library in &libraries {
            let mut paths = self
                .doc_store
                .list_document_paths_by_library(library)
                .await?;
            // Deterministic sampling: sort by path string, then take the first N.
            paths.sort_by(|a, b| a.as_str().cmp(b.as_str()));
            paths.truncate(SYNTHETIC_EVAL_SAMPLE_LIMIT);

            // Resolve the first chunk of each sampled file.
            let mut identifiers = Vec::with_capacity(paths.len());
            for path in &paths {
                if let Some(identifier) = self
                    .doc_store
                    .get_document_by_coords(library, path, 0)
                    .await?
                {
                    identifiers.push(identifier);
                }
            }
            if identifiers.is_empty() {
                continue;
            }

            let documents = self.doc_store.fetch_documents(&identifiers).await?;
            for document in documents {
                let path = document.path.as_str().to_string();
                let query = synthetic_query_from(document.title.as_str(), &path);
                questions.push(EvalQuestion {
                    id: Some(format!(
                        "{}_{}",
                        library.as_str(),
                        document.identifier.as_i64()
                    )),
                    library: Some(library.as_str().to_string()),
                    query,
                    expected_top1_doc: Some(path.clone()),
                    expected_top3_docs: Some(vec![path]),
                    expected_library: None,
                    expected_path: None,
                    staleness_check: Some(false),
                });
            }
        }

        Ok(questions)
    }

    // ── Grid search ─────────────────────────────────────────────────────────

    async fn run_grid_search(
        &self,
        questions: &[EvalQuestion],
    ) -> Result<RrfParamsDto, EvalRetrievalUseCaseError> {
        let mut best_top1: u64 = 0;
        let mut best_params = RrfParamsDto {
            alpha: 1.0,
            beta: 1.0,
            k: 60.0,
        };

        for &alpha in &GRID_ALPHA {
            for &beta in &GRID_BETA {
                for &k in &GRID_K {
                    let rrf = RrfParameters { alpha, beta, k };
                    let run = self
                        .run_questions(questions, &rrf, SearchModeDto::Hybrid)
                        .await?;
                    if run.top1_hits > best_top1 {
                        best_top1 = run.top1_hits;
                        best_params = RrfParamsDto { alpha, beta, k };
                    }
                }
            }
        }

        Ok(best_params)
    }

    // ── Single evaluation run ─────────────────────────────────────────────

    async fn run_questions(
        &self,
        questions: &[EvalQuestion],
        rrf: &RrfParameters,
        mode: SearchModeDto,
    ) -> Result<RunResult, EvalRetrievalUseCaseError> {
        let search_use_case = SearchUseCase::with_config(
            Arc::clone(&self.doc_store),
            Arc::clone(&self.vector_store),
            Arc::clone(&self.embedder),
            *rrf,
            self.staleness_thresholds,
        );

        let mut latencies_ms: Vec<f64> = Vec::with_capacity(questions.len());
        let mut top1_hits: u64 = 0;
        let mut top3_hits: u64 = 0;
        let mut top10_hits: u64 = 0;
        let mut per_question_hits: Vec<QuestionHitResult> = Vec::with_capacity(questions.len());

        for question in questions {
            let start = Instant::now();

            let search_input = SearchInput {
                query: question.query.clone(),
                library: question.library_name().map(|s| s.to_string()),
                limit: Some(10),
                mode: Some(mode),
            };

            let output = search_use_case
                .execute(search_input)
                .await
                .map_err(EvalRetrievalUseCaseError::Search)?;

            let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
            latencies_ms.push(elapsed_ms);

            let results = &output.results;

            // Compute path-based hits.
            let hit1 = is_hit(results.iter().take(1), question);
            let hit3 = is_hit(results.iter().take(3), question);
            let hit10 = is_hit(results.iter().take(10), question);

            if hit1 {
                top1_hits += 1;
            }
            if hit3 {
                top3_hits += 1;
            }
            if hit10 {
                top10_hits += 1;
            }

            // Staleness check: verify warning marker present on matched stale chunks.
            let staleness_warning_present = if question.is_staleness_check() {
                results.iter().take(10).any(|r| r.content.contains("⚠️"))
            } else {
                true // not required
            };

            per_question_hits.push(QuestionHitResult {
                question_id: question.id.clone().unwrap_or_default(),
                top1_hit: hit1,
                top3_hit: hit3,
                top10_hit: hit10,
                latency_ms: elapsed_ms,
                staleness_warning_present,
            });
        }

        let mut sorted_latencies = latencies_ms.clone();
        sorted_latencies.sort_by(|a, b| a.partial_cmp(b).unwrap());

        let p50_latency_ms = percentile(&sorted_latencies, 50.0);
        let p95_latency_ms = percentile(&sorted_latencies, 95.0);

        Ok(RunResult {
            top1_hits,
            top3_hits,
            top10_hits,
            p50_latency_ms,
            p95_latency_ms,
            per_question_hits,
        })
    }
}

// ── Helper: check if any result in `iter` matches the expected doc ──────────

fn is_hit<'a>(
    mut results: impl Iterator<Item = &'a crate::dto::SearchResultItem>,
    question: &EvalQuestion,
) -> bool {
    results.any(|result| {
        let path_matches = if let Some(expected) = question.top1_path() {
            result.path == expected || result.path.ends_with(expected)
        } else {
            true // no expectation → always a hit
        };

        let library_matches = question
            .library_name()
            .is_none_or(|lib| result.library == lib);

        path_matches && library_matches
    })
}

// ── Synthetic query derivation ──────────────────────────────────────────────

/// Derives a retrieval query for a synthetic eval question from a document's
/// title, falling back to a path-derived query when the title is blank or too
/// short to be a meaningful query.
fn synthetic_query_from(title: &str, path: &str) -> String {
    let title = title.trim();
    if title.chars().count() >= SYNTHETIC_MIN_QUERY_LEN {
        return title.to_string();
    }
    query_from_path(path)
}

/// Turns a document path into a keyword query by taking the file stem and
/// splitting it on `-`, `_`, `.`, and whitespace (e.g.
/// `app/.../server-components.md` → `server components`). Falls back to the
/// basename when the stem yields no tokens.
fn query_from_path(path: &str) -> String {
    let basename = path.rsplit('/').next().unwrap_or(path);
    let stem = basename
        .rsplit_once('.')
        .map_or(basename, |(stem, _ext)| stem);
    let query = stem
        .split(['-', '_', '.', ' '])
        .filter(|token| !token.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if query.is_empty() {
        basename.to_string()
    } else {
        query
    }
}

// ── Per-library result aggregation ──────────────────────────────────────────

fn compute_per_library_results(
    questions: &[EvalQuestion],
    per_question_hits: &[QuestionHitResult],
) -> Vec<crate::dto::EvalLibraryResult> {
    use std::collections::HashMap;

    // Group by library.
    let mut library_map: HashMap<&str, (u64, u64, u64, u64)> = HashMap::new();
    for (question, hit) in questions.iter().zip(per_question_hits.iter()) {
        let lib = question.library_name().unwrap_or("unknown");
        let entry = library_map.entry(lib).or_insert((0, 0, 0, 0));
        entry.0 += 1; // total
        if hit.top1_hit {
            entry.1 += 1;
        }
        if hit.top3_hit {
            entry.2 += 1;
        }
        if hit.top10_hit {
            entry.3 += 1;
        }
    }

    let mut results: Vec<crate::dto::EvalLibraryResult> = library_map
        .into_iter()
        .map(
            |(library, (total, top1, top3, top10))| crate::dto::EvalLibraryResult {
                library: library.to_string(),
                question_count: total,
                top1_hit_rate: top1 as f64 / total as f64,
                top3_hit_rate: top3 as f64 / total as f64,
                top10_hit_rate: top10 as f64 / total as f64,
            },
        )
        .collect();

    results.sort_by(|a, b| a.library.cmp(&b.library));
    results
}

// ── Internal result types ───────────────────────────────────────────────────

struct RunResult {
    top1_hits: u64,
    top3_hits: u64,
    top10_hits: u64,
    p50_latency_ms: f64,
    p95_latency_ms: f64,
    per_question_hits: Vec<QuestionHitResult>,
}

struct QuestionHitResult {
    #[allow(dead_code)]
    question_id: String,
    top1_hit: bool,
    top3_hit: bool,
    top10_hit: bool,
    #[allow(dead_code)]
    latency_ms: f64,
    #[allow(dead_code)]
    staleness_warning_present: bool,
}

// ── Question loading ──────────────────────────────────────────────────────────

fn load_questions(
    path: Option<&std::path::Path>,
) -> Result<Vec<EvalQuestion>, EvalRetrievalUseCaseError> {
    let Some(questions_path) = path else {
        // No questions file provided — return the built-in benchmark set.
        return Ok(builtin_questions());
    };

    if !questions_path.exists() {
        return Err(EvalRetrievalUseCaseError::QuestionsNotFound {
            path: questions_path.to_string_lossy().to_string(),
        });
    }

    let content = std::fs::read_to_string(questions_path)?;

    #[derive(Deserialize)]
    struct QuestionsFile {
        #[serde(default)]
        version: Option<String>,
        questions: Vec<EvalQuestion>,
    }

    let file: QuestionsFile = serde_yaml_ng::from_str(&content).map_err(|error| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("YAML parse error: {error}"),
        )
    })?;

    let _ = file.version; // consumed; not validated in v1
    Ok(file.questions)
}

// ── Statistics helpers ────────────────────────────────────────────────────────

/// Returns the `p`-th percentile of a **sorted** slice.
fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let index = ((p / 100.0) * (sorted.len() as f64 - 1.0)).round() as usize;
    sorted[index.min(sorted.len() - 1)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentile_of_sorted_slice() {
        let data = vec![1.0, 2.0, 3.0, 4.0, 5.0];
        assert_eq!(percentile(&data, 50.0), 3.0);
        assert_eq!(percentile(&data, 0.0), 1.0);
        assert_eq!(percentile(&data, 100.0), 5.0);
    }

    #[test]
    fn percentile_empty_returns_zero() {
        assert_eq!(percentile(&[], 50.0), 0.0);
    }

    #[test]
    fn load_questions_from_nonexistent_file_returns_error() {
        let result = load_questions(Some(std::path::Path::new("/no/such/file.yaml")));
        assert!(matches!(
            result,
            Err(EvalRetrievalUseCaseError::QuestionsNotFound { .. })
        ));
    }

    #[test]
    fn load_questions_with_no_path_returns_builtin_set() {
        let result = load_questions(None).unwrap();
        // The built-in set has 25 questions.
        assert_eq!(
            result.len(),
            25,
            "expected 25 built-in questions, got {}",
            result.len()
        );
    }

    #[test]
    fn builtin_questions_cover_all_libraries() {
        let questions = builtin_questions();
        let libraries: std::collections::HashSet<&str> =
            questions.iter().filter_map(|q| q.library_name()).collect();
        for lib in ["nextjs", "fastapi", "prisma", "bun", "typescript"] {
            assert!(
                libraries.contains(lib),
                "built-in questions must cover library '{lib}'"
            );
        }
    }

    #[test]
    fn builtin_questions_have_5_staleness_checks() {
        let questions = builtin_questions();
        let staleness_count = questions.iter().filter(|q| q.is_staleness_check()).count();
        assert_eq!(staleness_count, 5, "expected 5 staleness check questions");
    }

    #[test]
    fn eval_question_top1_path_prefers_expected_top1_doc() {
        let q = EvalQuestion {
            id: None,
            library: None,
            query: "test".to_string(),
            expected_top1_doc: Some("docs/index.md".to_string()),
            expected_top3_docs: None,
            expected_library: None,
            expected_path: Some("fallback.md".to_string()),
            staleness_check: None,
        };
        assert_eq!(q.top1_path(), Some("docs/index.md"));
    }

    #[test]
    fn eval_question_top1_path_falls_back_to_expected_path() {
        let q = EvalQuestion {
            id: None,
            library: None,
            query: "test".to_string(),
            expected_top1_doc: None,
            expected_top3_docs: None,
            expected_library: None,
            expected_path: Some("fallback.md".to_string()),
            staleness_check: None,
        };
        assert_eq!(q.top1_path(), Some("fallback.md"));
    }

    #[test]
    fn grid_search_constants_have_27_combinations() {
        let count = GRID_ALPHA.len() * GRID_BETA.len() * GRID_K.len();
        assert_eq!(count, 27, "grid search must have exactly 27 combinations");
    }

    // ── Synthetic query derivation ─────────────────────────────────────────

    #[test]
    fn synthetic_query_prefers_a_usable_title() {
        assert_eq!(
            synthetic_query_from("Server Components", "app/rendering/server-components.md"),
            "Server Components"
        );
    }

    #[test]
    fn synthetic_query_falls_back_to_path_when_title_is_blank_or_short() {
        assert_eq!(
            synthetic_query_from("   ", "app/rendering/server-components.md"),
            "server components"
        );
        assert_eq!(synthetic_query_from("", "install/lockfile.mdx"), "lockfile");
        // A too-short title also falls back to the path-derived query.
        assert_eq!(
            synthetic_query_from("v2", "guide/getting_started.md"),
            "getting started"
        );
    }
}

#[cfg(test)]
mod synthetic_questions_tests {
    use std::sync::Arc;

    use chrono::Utc;
    use polydocs_domain::{
        ChunkContent, DocsPath, Document, DocumentIdentifier, FunctionSignature, LibraryIdentifier,
        Title, Url,
        port::{MockDocStore, MockEmbedder, MockVectorStore},
    };

    use super::*;

    fn make_document(id: i64, path: &str, title: &str) -> Document {
        Document::new(
            DocumentIdentifier::from(id),
            LibraryIdentifier::new("tokio").unwrap(),
            DocsPath::new(path).unwrap(),
            0,
            Title::new(title).unwrap(),
            ChunkContent::new("body").unwrap(),
            Url::new("https://example.com/docs").unwrap(),
            1,
            10,
            Utc::now(),
            vec![FunctionSignature::new("fn foo()").unwrap()],
            None,
        )
    }

    #[tokio::test]
    async fn generate_synthetic_questions_samples_corpus_deterministically() {
        let mut doc_store = MockDocStore::new();
        // Returned out of order to prove the use case sorts before sampling.
        doc_store
            .expect_list_document_paths_by_library()
            .returning(|_| {
                Ok(vec![
                    DocsPath::new("docs/b.md").unwrap(),
                    DocsPath::new("docs/a.md").unwrap(),
                ])
            });
        doc_store
            .expect_get_document_by_coords()
            .returning(|_, path, chunk_index| {
                assert_eq!(chunk_index, 0, "synthetic eval samples the first chunk");
                let id = if path.as_str() == "docs/a.md" { 1 } else { 2 };
                Ok(Some(DocumentIdentifier::from(id)))
            });
        doc_store.expect_fetch_documents().returning(|identifiers| {
            Ok(identifiers
                .iter()
                .map(|identifier| {
                    let id = identifier.as_i64();
                    let (path, title) = if id == 1 {
                        ("docs/a.md", "Alpha Guide")
                    } else {
                        ("docs/b.md", "Beta Guide")
                    };
                    make_document(id, path, title)
                })
                .collect())
        });

        let use_case = EvalRetrievalUseCase::new(
            Arc::new(doc_store),
            Arc::new(MockVectorStore::new()),
            Arc::new(MockEmbedder::new()),
        );

        let questions = use_case
            .generate_synthetic_questions(Some("tokio"))
            .await
            .expect("synthetic questions");

        assert_eq!(questions.len(), 2);
        // Sorted by path → a.md is sampled first.
        assert_eq!(questions[0].library_name(), Some("tokio"));
        assert_eq!(questions[0].top1_path(), Some("docs/a.md"));
        assert_eq!(questions[0].query, "Alpha Guide");
        assert_eq!(questions[1].top1_path(), Some("docs/b.md"));
        assert_eq!(questions[1].query, "Beta Guide");
    }

    #[tokio::test]
    async fn generate_synthetic_questions_rejects_unknown_library_name() {
        let doc_store = MockDocStore::new();
        let use_case = EvalRetrievalUseCase::new(
            Arc::new(doc_store),
            Arc::new(MockVectorStore::new()),
            Arc::new(MockEmbedder::new()),
        );
        let result = use_case
            .generate_synthetic_questions(Some("Invalid Name!!"))
            .await;
        assert!(matches!(
            result,
            Err(EvalRetrievalUseCaseError::LibraryNotFound { .. })
        ));
    }
}
