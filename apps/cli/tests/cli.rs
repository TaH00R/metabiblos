use std::{
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::{Arc, atomic::AtomicBool},
    time::Duration,
};

use metabiblos_core::{ImportOptions, import};

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_metabiblos")
}
fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures").join(name)
}
fn run(dir: &Path, args: &[&str]) -> Output {
    Command::new(bin()).current_dir(dir).args(args).output().unwrap()
}
fn code(output: &Output) -> i32 {
    output.status.code().unwrap()
}

#[test]
fn documented_workflow() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["sample.md", "sample.epub", "sample.pdf", "sample.txt"] {
        let input = fixture(name);
        let project = format!("{name}.mbb");
        let out = run(dir.path(), &["import", input.to_str().unwrap(), "--project", &project]);
        assert_eq!(code(&out), 0, "{}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(code(&run(dir.path(), &["validate", &project])), 0);
        let json = run(dir.path(), &["inspect", &project, "--json"]);
        serde_json::from_slice::<metabiblos_model::Book>(&json.stdout).unwrap();
        let html =
            run(dir.path(), &["export", &project, "--format", "html", "--theme", "paper", "--out", "b.html"]);
        assert_eq!(code(&html), 0);
        assert!(std::fs::read_to_string(dir.path().join("b.html")).unwrap().starts_with("<!DOCTYPE html>"));
        assert_eq!(code(&run(dir.path(), &["export", &project, "--format", "site", "--out", "b.zip"])), 0);
        assert!(std::fs::read(dir.path().join("b.zip")).unwrap().starts_with(b"PK"));
    }
    let epub = fixture("sample.epub");
    let args =
        ["convert", epub.to_str().unwrap(), "--format", "site", "--theme", "midnight", "--out", "c.zip"];
    assert_eq!(code(&run(dir.path(), &args)), 0);
}

#[test]
fn exit_codes() {
    let dir = tempfile::tempdir().unwrap();
    let sample = fixture("sample.md");
    let sample = sample.to_str().unwrap();
    let scan = fixture("scan-only.pdf");
    let out = run(dir.path(), &["import", scan.to_str().unwrap(), "--project", "s.mbb"]);
    assert_eq!(code(&out), 3);
    assert!(String::from_utf8_lossy(&out.stderr).contains("OCR_REQUIRED"));
    assert!(!dir.path().join("s.mbb").exists(), "a failed import leaves nothing");
    assert_eq!(code(&run(dir.path(), &["frobnicate"])), 2);
    assert_eq!(code(&run(dir.path(), &["import", "missing.md", "--project", "x.mbb"])), 2);
    assert_eq!(code(&run(dir.path(), &["convert", sample, "--theme", "nope", "--out", "x.html"])), 2);
    assert_eq!(code(&run(dir.path(), &["convert", sample, "--out", "no/such/dir/x.html"])), 5);
    assert_eq!(code(&run(dir.path(), &["validate", "missing.mbb"])), 3);
    assert_eq!(code(&run(dir.path(), &["import", sample, "--project", "a.mbb"])), 0);
    assert_eq!(code(&run(dir.path(), &["import", sample, "--project", "a.mbb"])), 2, "never overwrites");
    assert_eq!(code(&run(dir.path(), &["serve", "--bind", "0.0.0.0:0"])), 4);
}

#[test]
fn relative_images_stay_inside_the_folder() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("book")).unwrap();
    let mut png = vec![];
    // Smallest useful PNG: header claims are all the importer needs.
    png.extend(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x02\0\0\0\x90wS\xde");
    png.extend(b"\0\0\0\x0cIDATx\x9cc\xf8\xcf\xc0\0\0\x03\x01\x01\0\xc9\xfe\x92\xef\0\0\0\0IEND\xaeB`\x82");
    std::fs::write(dir.path().join("secret.png"), &png).unwrap();
    std::fs::write(dir.path().join("book/in side.png"), &png).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(dir.path().join("secret.png"), dir.path().join("book/link.png")).unwrap();
    std::fs::write(
        dir.path().join("book/b.md"),
        "text\n\n![ok](in%20side.png)\n\n![up](../secret.png)\n\n![link](link.png)\n\n![none](none.png)\n",
    )
    .unwrap();
    let out = run(dir.path(), &["import", "book/b.md", "--project", "b.mbb"]);
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(code(&out), 0, "{err}");
    // Without a link, as on Windows, that picture is simply missing.
    let (outside, missing) = if cfg!(unix) { (2, 1) } else { (1, 2) };
    assert_eq!(err.matches("outside the document's folder").count(), outside, "{err}");
    assert_eq!(err.matches("file not found").count(), missing, "{err}");
    assert_eq!(std::fs::read_dir(dir.path().join("b.mbb/assets")).unwrap().count(), 1);
}

fn limited(options: ImportOptions, name: &str, cancel: bool) -> String {
    let out = tempfile::tempdir().unwrap();
    let cancel = Arc::new(AtomicBool::new(cancel));
    import(&options, &fixture(name), name, out.path(), &cancel, &mut |_, _| {}).unwrap_err().code
}

#[test]
fn time_limit_and_cancel_stop_the_worker() {
    let options = || ImportOptions::new(bin().into());
    assert_eq!(
        limited(ImportOptions { timeout: Duration::ZERO, ..options() }, "sample.epub", false),
        "IMPORT_TIMEOUT"
    );
    assert_eq!(limited(options(), "sample.epub", true), "CANCELED");
}

/// Other systems have no memory limit yet; there only the time limit stops a bad book.
#[cfg(target_os = "linux")]
#[test]
fn the_memory_limit_is_enforced() {
    let starved = ImportOptions { memory_bytes: 1 << 20, ..ImportOptions::new(bin().into()) };
    // Depending on which allocation fails first, the worker reports the failure or dies.
    let code = limited(starved, "sample.epub", false);
    assert!(["WORKER_CRASHED", "PARSER_FAILURE", "WORKER_FAILED"].contains(&code.as_str()), "{code}");
}
