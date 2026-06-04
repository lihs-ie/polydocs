use std::{
    fs,
    path::{Path, PathBuf},
};

use git2::{IndexAddOption, Oid, Repository, Signature};
use polydocs_domain::{BaseUrl, Cloner, ClonerError, CommitSha, DocsPath};
use polydocs_infrastructure::git::Git2Cloner;
use tempfile::TempDir;

struct GitFixture {
    _temp: TempDir,
    public_url: BaseUrl,
    remote_path: PathBuf,
    first: CommitSha,
    second: CommitSha,
    third: CommitSha,
}

impl GitFixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().expect("tempdir");
        let work_path = temp.path().join("work");
        let remote_path = temp.path().join("remote.git");
        fs::create_dir_all(&work_path).expect("work dir");

        let repo = Repository::init(&work_path).expect("init work repo");
        write_file(&work_path, "docs/guide.md", "first docs\n");
        write_file(&work_path, "src/lib.rs", "pub fn first() {}\n");
        let first = commit_all(&repo, "initial docs");

        write_file(&work_path, "docs/guide.md", "second docs\n");
        write_file(&work_path, "src/lib.rs", "pub fn second() {}\n");
        let second = commit_all(&repo, "update docs and source");

        write_file(&work_path, "docs/guide.md", "first docs\n");
        let third = commit_all(&repo, "revert docs content");

        Repository::init_bare(&remote_path).expect("init bare remote");
        let mut remote = repo
            .remote("origin", remote_path.to_str().expect("remote path"))
            .expect("add remote");
        remote
            .push(&["+refs/heads/main:refs/heads/main"], None)
            .expect("push main");

        Self {
            _temp: temp,
            public_url: BaseUrl::new("https://example.invalid/polydocs-fixture.git")
                .expect("public url"),
            remote_path,
            first: CommitSha::new(first.to_string()).expect("first sha"),
            second: CommitSha::new(second.to_string()).expect("second sha"),
            third: CommitSha::new(third.to_string()).expect("third sha"),
        }
    }

    fn cloner(&self) -> Git2Cloner {
        Git2Cloner::new(None).with_url_rewrite(
            self.public_url.as_str(),
            self.remote_path.to_str().expect("remote path"),
        )
    }
}

#[tokio::test]
async fn cloner_fetches_head_clones_sparse_checkout_and_diffs_docs_paths() {
    let fixture = GitFixture::new();
    let cloner = fixture.cloner();
    let docs_path = DocsPath::new("docs").expect("docs path");
    let dest = fixture._temp.path().join("clone");

    let head = cloner
        .fetch_head_sha(&fixture.public_url, "main")
        .await
        .expect("head sha");
    assert_eq!(head, fixture.third);

    let cloned_sha = cloner
        .clone_sparse(&fixture.public_url, "main", &docs_path, &dest)
        .await
        .expect("clone sparse");
    assert_eq!(cloned_sha, fixture.third);
    assert!(dest.join("docs/guide.md").exists());
    assert!(!dest.join("src/lib.rs").exists());

    let changed_paths = cloner
        .diff_paths(&dest, &fixture.first, &fixture.second, &docs_path)
        .await
        .expect("diff paths");
    // diff_paths returns docs-dir-relative paths ("guide.md"), NOT repo-relative
    // ("docs/guide.md"), matching the full-rebuild branch and `documents.path`.
    assert_eq!(
        changed_paths,
        vec![DocsPath::new("guide.md").expect("changed path")]
    );
}

#[tokio::test]
async fn cloner_diff_paths_reports_paths_changed_between_commits_even_when_final_tree_matches() {
    let fixture = GitFixture::new();
    let cloner = fixture.cloner();
    let docs_path = DocsPath::new("docs").expect("docs path");
    let dest = fixture._temp.path().join("clone");

    cloner
        .clone_sparse(&fixture.public_url, "main", &docs_path, &dest)
        .await
        .expect("clone sparse");

    let changed_paths = cloner
        .diff_paths(&dest, &fixture.first, &fixture.third, &docs_path)
        .await
        .expect("diff paths");

    assert_eq!(
        changed_paths,
        vec![DocsPath::new("guide.md").expect("changed path")]
    );
}

#[tokio::test]
async fn cloner_maps_missing_branch_to_not_found_without_retrying() {
    let fixture = GitFixture::new();
    let cloner = fixture.cloner();

    let error = cloner
        .fetch_head_sha(&fixture.public_url, "missing")
        .await
        .expect_err("missing branch");

    assert!(matches!(error, ClonerError::NotFound { .. }));
}

fn write_file(root: &Path, relative: &str, content: &str) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().expect("parent")).expect("parent dir");
    fs::write(path, content).expect("write file");
}

fn commit_all(repo: &Repository, message: &str) -> Oid {
    let mut index = repo.index().expect("index");
    index
        .add_all(["*"], IndexAddOption::DEFAULT, None)
        .expect("add all");
    index.write().expect("write index");
    let tree_id = index.write_tree().expect("write tree");
    let tree = repo.find_tree(tree_id).expect("tree");
    let signature = Signature::now("Polydocs Test", "polydocs@example.com").expect("signature");
    let parent = repo
        .head()
        .ok()
        .and_then(|head| head.target())
        .map(|oid| repo.find_commit(oid).expect("parent commit"));
    let parent_refs = parent.iter().collect::<Vec<_>>();
    let oid = repo
        .commit(
            Some("refs/heads/main"),
            &signature,
            &signature,
            message,
            &tree,
            &parent_refs,
        )
        .expect("commit");
    repo.set_head("refs/heads/main").expect("set head");
    oid
}
