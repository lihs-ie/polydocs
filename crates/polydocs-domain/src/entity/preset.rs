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
}

impl Preset {
    pub fn new(
        identifier: PresetIdentifier,
        name: LibraryName,
        repo: BaseUrl,
        branch: String,
        docs_path: DocsPath,
        base_url: BaseUrl,
        extensions: Vec<String>,
    ) -> Self {
        Self {
            identifier,
            name,
            repo,
            branch,
            docs_path,
            base_url,
            extensions,
        }
    }
}
