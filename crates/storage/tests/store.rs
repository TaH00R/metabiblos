use std::path::PathBuf;

use metabiblos_model::*;
use metabiblos_parsers::*;
use metabiblos_renderer::theme;
use metabiblos_storage::*;

struct Fixture {
    dir: tempfile::TempDir,
    book: Book,
    pictures: Vec<(Asset, Vec<u8>)>,
    source: PathBuf,
}

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let source: PathBuf = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/sample.epub").into();
    let bytes = std::fs::read(&source).unwrap();
    let request =
        ParseRequest { bytes: &bytes, filename: "sample.epub", limits: Limits::default(), resolver: None };
    let out = parse(&request, &mut |_, _| {}).unwrap();
    Fixture { book: out.book, pictures: out.assets, source, dir }
}

impl Fixture {
    fn create(&self) -> Result<Project, StoreError> {
        let paper = theme("paper").unwrap();
        Project::create(
            &self.dir.path().join("p.mbb"),
            &self.book,
            &|asset| {
                let found = self.pictures.iter().find(|(a, _)| a.id == asset.id);
                Ok(found.ok_or(std::io::ErrorKind::NotFound)?.1.clone())
            },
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
    let mut f = fixture();
    f.pictures.clear();
    assert!(f.create().is_err());
    assert_eq!(std::fs::read_dir(f.dir.path()).unwrap().count(), 0);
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
