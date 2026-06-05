use crate::{BaseUrl, DocsPath, LibraryName, PresetIdentifier};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preset {
    pub identifier: PresetIdentifier,
    pub name: LibraryName,
    pub repo: BaseUrl,
    pub branch: String,
    pub docs_path: DocsPath,
    pub base_url: BaseUrl,
    pub extensions: Vec<String>,
    /// One-line human-readable summary of the library, used for discovery.
    pub description: Option<String>,
    /// Free-form search keywords aiding preset discovery.
    pub keywords: Vec<String>,
}

impl Preset {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        identifier: PresetIdentifier,
        name: LibraryName,
        repo: BaseUrl,
        branch: String,
        docs_path: DocsPath,
        base_url: BaseUrl,
        extensions: Vec<String>,
        description: Option<String>,
        keywords: Vec<String>,
    ) -> Self {
        Self {
            identifier,
            name,
            repo,
            branch,
            docs_path,
            base_url,
            extensions,
            description,
            keywords,
        }
    }
}
