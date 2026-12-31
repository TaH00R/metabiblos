use std::{collections::HashMap, io::Read};

use metabiblos_model::*;
use metabiblos_parsers::*;
use metabiblos_renderer::*;

fn load(name: &str) -> (Book, HashMap<String, Vec<u8>>) {
    let bytes = std::fs::read(format!("{}/../../fixtures/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let request = ParseRequest { bytes: &bytes, filename: name, limits: Limits::default(), resolver: None };
    let out = parse(&request, &mut |_, _| {}).unwrap();
    (out.book, out.assets.into_iter().map(|(a, b)| (a.path, b)).collect())
}

fn render(name: &str, format: Format) -> Vec<u8> {
    let (book, assets) = load(name);
    export(&book, &theme("paper").unwrap(), format, &|a| Ok(assets[&a.path].clone())).unwrap()
}

#[test]
fn golden_reader_markup() {
    let (book, assets) = load("sample.md");
    let files = site_files(&normalize_ids(&book), &theme("paper").unwrap(), &|a| Ok(assets[&a.path].clone()))
        .unwrap();
    let pages: String = files
        .iter()
        .filter(|f| f.0.ends_with(".html"))
        .map(|f| format!("==== {}\n{}", f.0, String::from_utf8_lossy(&f.1)))
        .collect();
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/golden/sample.md.html.txt");
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(path, &pages).unwrap();
    }
    assert!(std::fs::read_to_string(path).unwrap() == pages, "rendered markup differs from {path}");
}

#[test]
fn hostile_content_is_inert_in_both_formats() {
    let html = String::from_utf8(render("hostile.epub", Format::Html)).unwrap();
    assert_eq!(html.matches("<script").count(), 1, "only the reader script");
    for bad in ["<iframe", "<svg", "href=\"javascript", "<img src=x", "root:x", "src=\"http"] {
        assert!(!html.contains(bad), "{bad}");
    }
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(render("hostile.epub", Format::Site))).unwrap();
    let mut index = String::new();
    zip.by_name("search-index.js").unwrap().read_to_string(&mut index).unwrap();
    assert!(!index.contains('<'));
}

#[test]
fn same_revision_exports_identical_bytes() {
    let (book, assets) = load("sample.epub");
    for format in [Format::Html, Format::Site] {
        let run =
            || export(&book, &theme("sepia").unwrap(), format, &|a| Ok(assets[&a.path].clone())).unwrap();
        assert!(run() == run());
    }
}

#[test]
fn tampered_or_missing_images_stop_the_export() {
    let (book, _) = load("sample.epub");
    let paper = theme("paper").unwrap();
    let tampered = export(&book, &paper, Format::Html, &|_| Ok(vec![1, 2, 3])).unwrap_err();
    assert_eq!(tampered.code(), "EXPORT_FAILED");
    let missing =
        export(&book, &paper, Format::Site, &|_| Err(std::io::ErrorKind::NotFound.into())).unwrap_err();
    assert_eq!(missing.code(), "MISSING_ASSET");
}

#[test]
fn file_names_are_safe() {
    let (mut book, _) = load("sample.txt");
    book.metadata.title = "../../Étude: \"No. 1\"\n".into();
    assert_eq!(file_name(&book, Format::Site), "tude-no-1.zip");
    book.metadata.title = "日本".into();
    assert_eq!(file_name(&book, Format::Html), "book.html");
}
