use metabiblos_model::*;
use metabiblos_parsers::*;

fn run(name: &str) -> Result<ParseOutput, ParseError> {
    let path = format!("{}/../../fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    let bytes = std::fs::read(path).unwrap();
    let request = ParseRequest { bytes: &bytes, filename: name, limits: Limits::default(), resolver: None };
    parse(&request, &mut |_, _| {})
}

fn markdown(text: &str) -> ParseOutput {
    let request =
        ParseRequest { bytes: text.as_bytes(), filename: "t.md", limits: Limits::default(), resolver: None };
    parse(&request, &mut |_, _| {}).unwrap()
}

/// Compares the whole semantic document, IDs aside, with a reviewed file.
fn golden(name: &str) {
    let book = normalize_ids(&run(name).unwrap().book);
    let current = serde_json::to_string_pretty(&book).unwrap() + "\n";
    let path = format!("{}/../../fixtures/golden/{name}.json", env!("CARGO_MANIFEST_DIR"));
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::create_dir_all(std::path::Path::new(&path).parent().unwrap()).unwrap();
        std::fs::write(&path, &current).unwrap();
    }
    assert!(std::fs::read_to_string(&path).unwrap() == current, "{name} differs from {path}");
}

#[test]
fn golden_markdown() {
    golden("sample.md");
}
#[test]
fn golden_text() {
    golden("sample.txt");
}
#[test]
fn golden_epub() {
    golden("sample.epub");
}
#[test]
fn golden_pdf() {
    golden("sample.pdf");
}

fn codes(book: &Book) -> Vec<&str> {
    book.diagnostics.iter().map(|d| d.code.as_str()).collect()
}

#[test]
fn rejects_bad_inputs_with_specific_codes() {
    for (name, code) in [
        ("bad-traversal.epub", "UNSAFE_ARCHIVE"),
        ("bad-duplicate.epub", "UNSAFE_ARCHIVE"),
        ("bad-symlink.epub", "UNSAFE_ARCHIVE"),
        ("bad-bomb.epub", "ARCHIVE_LIMIT"),
        ("bad-drm.epub", "UNSUPPORTED_ENCRYPTED_INPUT"),
        ("bad-truncated.epub", "MALFORMED_EPUB"),
        ("bad-encrypted.pdf", "UNSUPPORTED_ENCRYPTED_INPUT"),
        ("bad-truncated.pdf", "MALFORMED_PDF"),
        ("scan-only.pdf", "OCR_REQUIRED"),
    ] {
        assert_eq!(run(name).unwrap_err().code, code, "{name}");
    }
}

#[test]
fn missing_chapter_is_reported_not_hidden() {
    let out = run("bad-missing-chapter.epub").unwrap();
    assert!(codes(&out.book).contains(&"SPINE_ITEM_MISSING"));
}

#[test]
fn hostile_epub_is_reduced_to_inert_content() {
    let out = run("hostile.epub").unwrap();
    let json = serde_json::to_string(&out.book).unwrap();
    assert!(!json.contains("javascript:") && !json.contains("file:///") && !json.contains("root:"));
    assert!(json.contains("Safe text </script><img src=x"), "literal text is kept as text");
    let codes = codes(&out.book);
    for code in
        ["LINKS_DROPPED", "UNSUPPORTED_ELEMENT", "SVG_SKIPPED", "REMOTE_IMAGE_SKIPPED", "IMAGE_TOO_LARGE"]
    {
        assert!(codes.contains(&code), "{code} missing from {codes:?}");
    }
}

#[test]
fn markdown_byte_ranges_point_at_the_source() {
    let text = "\u{feff}# T\n\nhéllo *wörld*\n";
    let out = markdown(text);
    let block = &out.book.chapters[0].blocks[0];
    let [a, b] = block.provenance[0].byte_range.unwrap();
    assert_eq!(text[a as usize..b as usize].trim(), "héllo *wörld*");
}

#[test]
fn markdown_edge_cases_keep_text() {
    let out = markdown(
        "No heading here.\n\n[gone](#nowhere) ![alt](pic.png)\n\nline  \nbreak <b>x</b>\n\n- [ ] task\n- a\n\n  b\n",
    );
    let text: String = {
        let mut t = String::new();
        walk_blocks(&out.book.chapters[0].blocks, &mut |b| t += &(own_text(b) + "|"));
        t
    };
    assert_eq!(text, "No heading here.|gone alt|line break x||[ ] task|a|b|");
    for code in ["LINKS_DROPPED", "IMAGE_MISSING", "INLINE_HTML_IGNORED"] {
        assert!(codes(&out.book).contains(&code), "{code}");
    }
}

#[test]
fn mixed_text_and_image_keeps_order() {
    let md =
        std::fs::read_to_string(format!("{}/../../fixtures/sample.md", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let start = md.find("data:image").unwrap();
    let uri = &md[start..start + md[start..].find(' ').unwrap()];
    let out = markdown(&format!("before ![pic]({uri}) after **x ![in]({uri})**\n"));
    let kinds: Vec<String> = out.book.chapters[0].blocks.iter().map(own_text).collect();
    assert_eq!(kinds, ["before", "pic", "after x", "in"]);
    assert_eq!(out.assets.len(), 1, "identical images are stored once");
}

#[test]
fn deep_nesting_is_bounded() {
    let quotes = ">".repeat(5_000) + " x";
    let request = ParseRequest {
        bytes: quotes.as_bytes(),
        filename: "t.md",
        limits: Limits::default(),
        resolver: None,
    };
    assert_eq!(parse(&request, &mut |_, _| {}).unwrap_err().code, "NESTING_LIMIT");
    let html = format!("{}deep{}\n", "<div><em>".repeat(3_000), "</em></div>".repeat(3_000));
    let out = markdown(&html);
    assert!(serde_json::to_string(&out.book).unwrap().contains("deep"));
    let lists = format!("{}deep\n", "<ul><li>".repeat(200));
    assert!(serde_json::to_string(&markdown(&lists).book).unwrap().contains("deep"));
}

#[test]
fn irregular_tables_are_squared_with_a_warning() {
    let out = markdown("<table><tr><td>a</td><td>b</td></tr><tr><td colspan=9>c</td></tr></table>\n");
    assert!(codes(&out.book).contains(&"TABLE_SIMPLIFIED"));
}

#[test]
fn unsupported_empty_and_non_utf8() {
    for (bytes, name, code) in [
        (&b""[..], "a.md", "EMPTY_INPUT"),
        (b"\xff\xfe\xfa", "a.txt", "INVALID_ENCODING"),
        (b"hello", "a.docx", "UNSUPPORTED_FORMAT"),
        (b"plain", "a.epub", "MALFORMED_EPUB"),
        (b"   \n\n", "a.txt", "NO_CONTENT"),
    ] {
        let request = ParseRequest { bytes, filename: name, limits: Limits::default(), resolver: None };
        assert_eq!(parse(&request, &mut |_, _| {}).unwrap_err().code, code, "{name}");
    }
}

#[test]
fn pdf_bullets_and_lone_title() {
    let book = run("untitled.pdf").unwrap().book;
    assert_eq!(book.metadata.title, "The Keeper");
    let titles: Vec<&str> = book.chapters.iter().map(|c| c.title.as_str()).collect();
    assert_eq!(titles, ["Winter", "Summer"]);
    let BlockKind::List { items, .. } = &book.chapters[0].blocks[1].kind else { panic!("expected a list") };
    let text: Vec<String> = items.iter().map(|i| own_text(&i.blocks[0])).collect();
    assert_eq!(text, ["Trim the wick", "Clean the glass and dry it"]);
}

#[test]
fn pdf_columns_are_read_one_at_a_time() {
    let book = run("columns.pdf").unwrap().book;
    let text: Vec<String> = book.chapters[0].blocks.iter().map(own_text).collect();
    assert_eq!(text.len(), 2, "{text:#?}");
    assert!(text[0].starts_with("The left column") && text[0].ends_with("settles on the bay."));
    assert!(text[1].starts_with("The right column") && text[1].ends_with("many days at once."));
}

#[test]
fn pdf_with_a_missing_encryption_record_is_not_encrypted() {
    assert!(run("dangling-encrypt.pdf").is_ok());
}

/// Real files that broke PDF readers. `expected.json` holds the reviewed outcome of each: an error
/// code, or how many words were read. Regenerate with UPDATE_GOLDEN=1 and review the difference.
#[test]
fn broken_pdfs_keep_working() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/broken-pdfs");
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.ends_with(".pdf"))
        .collect();
    names.sort();
    let outcome = |name: &String| -> serde_json::Value {
        match run(&format!("broken-pdfs/{name}")) {
            Err(e) => e.code.into(),
            Ok(out) => {
                let mut words = 0;
                for chapter in &out.book.chapters {
                    walk_blocks(&chapter.blocks, &mut |b| words += own_text(b).split_whitespace().count());
                }
                words.into()
            }
        }
    };
    let chunk = names.len().div_ceil(4);
    let actual: serde_json::Map<String, serde_json::Value> = std::thread::scope(|scope| {
        let parts: Vec<_> = names
            .chunks(chunk)
            .map(|part| scope.spawn(|| part.iter().map(|n| (n.clone(), outcome(n))).collect::<Vec<_>>()))
            .collect();
        parts.into_iter().flat_map(|p| p.join().unwrap()).collect()
    });
    let path = dir.join("expected.json");
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(&path, serde_json::to_string_pretty(&actual).unwrap() + "\n").unwrap();
    }
    let expected: serde_json::Map<String, serde_json::Value> =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let changed: Vec<String> = names
        .iter()
        .filter(|n| actual.get(*n) != expected.get(*n))
        .map(|n| format!("{n}: expected {:?}, got {:?}", expected.get(n), actual.get(n)))
        .collect();
    assert!(changed.is_empty(), "{changed:#?}");
}

#[test]
fn golden_academic_pdf() {
    golden("academic.pdf");
}

#[test]
fn academic_pdf_keeps_figures_formulas_tables_notes_and_parts() {
    let out = run("academic.pdf").unwrap();
    let chapters = &out.book.chapters;
    let titles: Vec<_> = chapters.iter().map(|c| (c.part.as_deref(), c.title.as_str())).collect();
    assert!(titles.contains(&(None, "2 Lenses")), "{titles:?}");
    let blocks: Vec<&Block> = chapters.iter().flat_map(|c| &c.blocks).collect();
    let picture = |id: &str| out.book.assets.iter().find(|a| a.id == id).unwrap();

    let figure = blocks.iter().find(|b| matches!(b.kind, BlockKind::Figure { .. })).unwrap();
    let BlockKind::Figure { asset_id, caption, .. } = &figure.kind else { unreachable!() };
    assert_eq!(inline_text(caption), "Figure 1.1 A ray meets a curved mirror.");
    assert!(picture(asset_id).width.unwrap() > 400, "cut at reading size");

    let formula = blocks.iter().find(|b| matches!(b.kind, BlockKind::Equation { .. })).unwrap();
    let BlockKind::Equation { asset_id, alt, .. } = &formula.kind else { unreachable!() };
    assert_eq!(alt.as_deref(), Some("B = L / (a + b + c) (1.1)"));
    picture(asset_id.as_deref().unwrap());

    let json = serde_json::to_string(&out.book).unwrap();
    for target in [figure, formula] {
        assert!(json.contains(&format!("\"href\":\"#{}\"", target.id)), "mentions become links");
    }
    let note = blocks.iter().find(|b| matches!(b.kind, BlockKind::Footnote { .. })).unwrap();
    assert!(json.contains(&format!("\"target\":\"{}\"", note.id)));

    let rows = blocks.iter().find_map(|b| match &b.kind {
        BlockKind::Table { rows, .. } => Some(rows),
        _ => None,
    });
    let rows: Vec<Vec<String>> =
        rows.unwrap().iter().map(|r| r.iter().map(|c| inline_text(&c.inlines)).collect()).collect();
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[2], ["Flint glass", "1.62"]);
    // Text after the table stays outside it, as a numbered list.
    assert!(
        blocks
            .iter()
            .any(|b| matches!(&b.kind, BlockKind::List { ordered: true, items, .. } if items.len() == 3))
    );
    // "well-" ends a line, and the book writes "well-made" elsewhere.
    assert!(json.contains("every keeper of a well-made tower"));
}

#[test]
fn running_out_of_time_costs_pictures_not_the_book() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/academic.pdf");
    let limits = Limits { time: std::time::Duration::ZERO, ..Limits::default() };
    let bytes = std::fs::read(path).unwrap();
    let request = ParseRequest { bytes: &bytes, filename: "academic.pdf", limits, resolver: None };
    let book = parse(&request, &mut |_, _| {}).unwrap().book;
    assert!(codes(&book).contains(&"PDF_PICTURES_INCOMPLETE") && book.assets.is_empty());
    assert!(serde_json::to_string(&book).unwrap().contains("every keeper of a well-made tower"));
}

#[test]
fn textbook_contents_last_lines_and_worded_formulas() {
    let out = run("textbook.pdf").unwrap();
    assert_eq!(out.book.metadata.title, "Lamps and Bells");
    // Two columns become one list, a level per chapter, and rows lead to their sections.
    let contents = serde_json::to_value(&out.book.chapters[0].blocks).unwrap();
    let lists: Vec<_> = contents.as_array().unwrap().iter().filter(|b| b["type"] == "list").collect();
    assert_eq!(lists.len(), 1);
    let rows: Vec<String> = lists[0]["items"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|item| item["blocks"].as_array().unwrap().clone())
        .flat_map(|b| match b["items"].as_array() {
            Some(items) => items.iter().map(|i| i["blocks"][0].clone()).collect(),
            None => vec![b],
        })
        .map(|b| b["inlines"].to_string())
        .collect();
    let order = [
        "Chapter 1",
        "1.1",
        "1.2",
        "1.3",
        "1.4",
        "1.5",
        "Exercises",
        "Chapter 2",
        "2.1",
        "2.2",
        "2.3",
        "2.4",
        "2.5",
        "Exercises",
    ];
    assert_eq!(rows.len(), order.len(), "{rows:#?}");
    for (row, start) in rows.iter().zip(order) {
        assert!(row.contains(&format!("\"{start}")), "{start} is not in {row}");
    }
    assert!(rows[1].contains("\"link\"") && rows[4].contains("\"link\""), "{rows:#?}");
    // The last line of a page is text even if it names the page's number. The running head is not.
    let text = serde_json::to_string(&out.book.chapters).unwrap();
    assert_eq!(text.matches("within a given line the").count(), 8);
    assert!(!text.contains("Lamps and Bells  "));
    // A formula with words stays whole.
    let mut formulas = vec![];
    for chapter in &out.book.chapters {
        walk_blocks(&chapter.blocks, &mut |b| {
            if let BlockKind::Equation { alt: Some(alt), .. } = &b.kind {
                formulas.push(alt.clone());
            }
        });
    }
    assert_eq!(formulas.len(), 1, "{formulas:?}");
    assert!(formulas[0].contains("if the hour") && formulas[0].contains("otherwise"));
}

/// The text version of a formula has its rows, fractions, roots, limits and scripts in reading order.
#[test]
fn formulas_read_in_order() {
    let book = run("formulas.pdf").unwrap().book;
    let mut texts = vec![];
    for chapter in &book.chapters {
        walk_blocks(&chapter.blocks, &mut |b| {
            if let BlockKind::Equation { alt: Some(alt), .. } = &b.kind {
                texts.push(alt.clone());
            }
        });
    }
    let expected = [
        "x_j = (x_1j; x_2j; ⋮; x_nj).",
        "X = (x_1, x_2, …, x_p),",
        "X^T = (x_11, x_21, …, x_n1; x_12, x_22, …, x_n2; ⋮, ⋮, ⋮; x_1p, x_2p, …, x_np),",
        "x_i^T = (x_i1, x_i2, …, x_ip).",
        "∑_(i=1)^n (a_i^2 + b_i)/√(1 + c_i) = ∫_0^1 f(x) dx (1)",
        "MSE = 1/n ∑_(i=1)^n(y_i − f̂(x_i))^2 (2)",
        "f(x) = {x^2, if x > 0; 0, otherwise}",
        "β̂ = (X^T X)^(−1)X^T y",
        "Pr(Y = j | X = x_0) = 1/K ∑_(i∈N_0) I(y_i = j)",
        "p(X) = e^(β_0+β_1 X)/(1 + e^(β_0+β_1 X))",
        "β̂_1 = (∑_(i=1)^n(x_i − x̄)(y_i − ȳ))/(∑_(i=1)^n(x_i − x̄)^2)",
        "f(x) = 1/(√(2π)σ) exp (−1/(2σ^2)(x − µ)^2)",
        "lim_(n→∞) (1 + 1/n)^n = e",
        "a = b + c (3); d = e + f^2 (4)",
        "A = [1, 0, 0; 0, 1, 0; 0, 0, 1] (1/2; 3)",
        "max_θ L(θ) = ∏_(i=1)^n p(x_i; θ)",
        "(n; k) = n!/(k!(n − k)!)",
        "x = (−b ± √(b^2 − 4ac))/(2a)",
        "x_(i_1)^(2^k) + ∫_(−∞)^∞ e^(−x^2) dx = √π",
    ];
    assert_eq!(texts, expected);
}
