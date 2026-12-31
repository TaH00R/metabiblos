use std::path::PathBuf;

use metabiblos_model::*;
use metabiblos_parsers::*;
use metabiblos_renderer::theme;
use metabiblos_storage::*;

struct Fixture {
    dir: tempfile::TempDir,
    book: Book,
    source: PathBuf,
}

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let source: PathBuf = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/sample.epub").into();
    let bytes = std::fs::read(&source).unwrap();
    let request =
        ParseRequest { bytes: &bytes, filename: "sample.epub", limits: Limits::default(), resolver: None };
    let out = parse(&request, &mut |_, _| {}).unwrap();
    std::fs::create_dir_all(dir.path().join("out/assets")).unwrap();
    for (asset, bytes) in &out.assets {
        std::fs::write(dir.path().join("out").join(&asset.path), bytes).unwrap();
    }
    Fixture { book: out.book, source, dir }
}

impl Fixture {
    fn create(&self) -> Result<Project, StoreError> {
        let paper = theme("paper").unwrap();
        Project::create(
            &self.dir.path().join("p.mbb"),
            &self.book,
            &self.dir.path().join("out"),
            &self.source,
            paper,
        )
    }
}

#[test]
fn a_project_reads_back_what_was_imported() {
    let f = fixture();
    let root = f.create().unwrap().root().to_owned();
    let project = Project::open(&root).unwrap();
    let current = project.current().unwrap();
    assert_eq!((project.document(&current).unwrap(), current.theme.id.as_str()), (f.book.clone(), "paper"));
    for asset in &f.book.assets {
        assert_eq!(sha256_hex(&project.read_asset(asset).unwrap()), asset.sha256);
    }
    assert!(matches!(f.create(), Err(StoreError::Exists(_))), "never overwrites");
}

#[test]
fn a_failed_import_leaves_nothing() {
    let f = fixture();
    std::fs::remove_dir_all(f.dir.path().join("out/assets")).unwrap();
    assert!(f.create().is_err());
    let left: Vec<_> = std::fs::read_dir(f.dir.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(left, ["out"]);
}

#[test]
fn damage_is_detected() {
    let f = fixture();
    let project = f.create().unwrap();
    let current = project.current().unwrap();
    let path = project.root().join(format!("documents/{}.json", current.document_sha256));
    let text = std::fs::read_to_string(&path).unwrap().replace("copper", "silver");
    std::fs::write(path, text).unwrap();
    assert!(matches!(project.document(&current), Err(StoreError::Corrupt(_))));
}
