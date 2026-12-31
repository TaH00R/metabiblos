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
    fn library(&self) -> Library {
        Library::open(&self.dir.path().join("lib")).unwrap()
    }
    fn add(&self, library: &Library) -> Project {
        library.add(&self.book, &self.dir.path().join("out"), &self.source, theme("paper").unwrap()).unwrap()
    }
}

#[test]
fn edits_survive_reopening() {
    let f = fixture();
    let library = f.library();
    let project = f.add(&library);
    let first = project.current().unwrap();
    let mut book = project.document(&first).unwrap();
    book.metadata.title = "Renamed".into();
    let second = project.commit(&first.id, Some(&book), None, "Edited").unwrap();
    let third = project.commit(&second.id, None, theme("midnight").as_ref(), "Theme").unwrap();
    assert_eq!(third.document_sha256, second.document_sha256);
    library.index(&project).unwrap();
    drop(library);

    let library = f.library();
    let (list, total) = library.list(10, 0).unwrap();
    assert_eq!((list[0].title.as_str(), total), ("Renamed", 1));
    let project = library.project(&book.id).unwrap();
    let current = project.current().unwrap();
    assert_eq!((current.id.as_str(), current.theme.id.as_str()), (third.id.as_str(), "midnight"));
    assert_eq!(project.document(&current).unwrap(), book);
    assert_eq!(project.document(&first).unwrap().metadata.title, "Harbour & Tide");
}

#[test]
fn stale_and_invalid_saves_change_nothing() {
    let f = fixture();
    let library = f.library();
    let project = f.add(&library);
    let first = project.current().unwrap();
    let mut book = project.document(&first).unwrap();
    book.chapters[0].title = "New".into();
    let second = project.commit(&first.id, Some(&book), None, "").unwrap();
    assert!(
        matches!(project.commit(&first.id, Some(&book), None, ""), Err(StoreError::Stale { current }) if current == second.id)
    );
    assert_eq!(project.commit(&second.id, Some(&book), None, "").unwrap().id, second.id, "no-op save");
    let mut bad = book.clone();
    bad.chapters.clear();
    assert!(matches!(project.commit(&second.id, Some(&bad), None, ""), Err(StoreError::Invalid(_))));
    let mut bad = book.clone();
    bad.assets.clear();
    bad.chapters[0].blocks.retain(|b| !matches!(b.kind, BlockKind::Figure { .. }));
    assert!(matches!(project.commit(&second.id, Some(&bad), None, ""), Err(StoreError::Invalid(_))));
    assert_eq!(project.current().unwrap().id, second.id);
}

#[test]
fn concurrent_saves_have_one_winner() {
    let f = fixture();
    let library = f.library();
    let project = f.add(&library);
    let first = project.current().unwrap();
    let book = project.document(&first).unwrap();
    let wins = std::thread::scope(|s| {
        let threads: Vec<_> = (0..8)
            .map(|i| {
                let (project, first, mut book) = (&project, &first, book.clone());
                s.spawn(move || {
                    book.metadata.title = format!("Writer {i}");
                    project.commit(&first.id, Some(&book), None, "").is_ok()
                })
            })
            .collect();
        threads.into_iter().filter(|_| true).map(|t| t.join().unwrap()).filter(|won| *won).count()
    });
    assert_eq!(wins, 1);
}

#[test]
fn a_crash_before_the_manifest_write_keeps_the_old_revision() {
    let f = fixture();
    let library = f.library();
    let project = f.add(&library);
    let first = project.current().unwrap();
    // State left behind if the process dies after writing the new files but before committing.
    std::fs::write(project.root().join("documents/half.json"), b"{\"id\":").unwrap();
    std::fs::write(project.root().join("revisions/orphan.json"), b"{}").unwrap();
    std::fs::write(project.root().join("manifest.tmp-x"), b"{").unwrap();
    std::fs::create_dir(f.dir.path().join("lib/projects/.staging-x")).unwrap();
    std::fs::write(f.dir.path().join("lib/tmp/upload"), b"x").unwrap();
    library
        .save_job(&JobRecord {
            id: "j".into(),
            kind: "import".into(),
            state: "running".into(),
            project_id: None,
            error_code: None,
            error_message: None,
        })
        .unwrap();
    drop(library);
    let library = f.library();
    assert_eq!(library.job("j").unwrap().error_code.as_deref(), Some("INTERRUPTED"));
    assert!(!f.dir.path().join("lib/projects/.staging-x").exists());
    let project = library.project(&f.book.id).unwrap();
    assert_eq!(project.current().unwrap().id, first.id);
    let mut book = project.document(&first).unwrap();
    book.metadata.title = "After".into();
    project.commit(&first.id, Some(&book), None, "").unwrap();
    assert!(!project.root().join("revisions/orphan.json").exists(), "garbage is collected");
}

#[test]
fn damage_is_detected() {
    let f = fixture();
    let library = f.library();
    let project = f.add(&library);
    let current = project.current().unwrap();
    let path = project.root().join(format!("documents/{}.json", current.document_sha256));
    let text = std::fs::read_to_string(&path).unwrap().replace("copper", "silver");
    std::fs::write(path, text).unwrap();
    assert!(matches!(project.document(&current), Err(StoreError::Corrupt(_))));
}

#[test]
fn history_is_bounded_and_keeps_the_import() {
    let f = fixture();
    let library = f.library();
    let project = f.add(&library);
    let first = project.current().unwrap();
    let mut book = project.document(&first).unwrap();
    let mut current = first.id.clone();
    for i in 0..KEEP_REVISIONS + 5 {
        book.metadata.title = format!("Title {i}");
        current = project.commit(&current, Some(&book), None, "").unwrap().id;
    }
    let manifest = project.manifest().unwrap();
    assert_eq!(manifest.revisions.len(), KEEP_REVISIONS);
    assert_eq!(manifest.revisions[0], first.id);
    assert_eq!(std::fs::read_dir(project.root().join("documents")).unwrap().count(), KEEP_REVISIONS);
}

#[test]
fn delete_removes_everything_and_ids_cannot_escape() {
    let f = fixture();
    let library = f.library();
    let project = f.add(&library);
    library.delete(&f.book.id).unwrap();
    assert!(!project.root().exists());
    assert_eq!(library.list(10, 0).unwrap().1, 0);
    for id in ["..", "../projects", "", "a/b", ".lock"] {
        assert!(matches!(library.project(id), Err(StoreError::NotFound)), "{id}");
    }
    assert!(Library::open(&f.dir.path().join("lib")).is_err(), "one server per directory");
}
