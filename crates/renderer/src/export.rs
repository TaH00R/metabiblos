use std::{
    collections::{HashMap, HashSet},
    fmt::Write as _,
    io::Write as _,
};

use base64::Engine;
use metabiblos_model::*;
use serde::{Deserialize, Serialize};
use zip::write::SimpleFileOptions;

use crate::{
    RenderError, Theme,
    html::{Places, Writer, escape, formula_css},
};

const READER_CSS: &str = include_str!("reader.css");
const READER_JS: &str = include_str!("reader.js");

/// Largest single-file export. Bigger books are refused, never truncated.
pub const MAX_SINGLE_HTML: u64 = 100 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Html,
    Site,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Html => "html",
            Self::Site => "zip",
        }
    }
}

/// Reads asset bytes by descriptor.
pub type AssetReader<'a> = dyn Fn(&Asset) -> std::io::Result<Vec<u8>> + 'a;

pub fn export(
    book: &Book,
    theme: &Theme,
    format: Format,
    read: &AssetReader,
) -> Result<Vec<u8>, RenderError> {
    match format {
        Format::Html => single_html(book, theme, read).map(String::into_bytes),
        Format::Site => site_zip(book, theme, read),
    }
}

/// Suggested download name: letters, digits and dashes only.
pub fn file_name(book: &Book, format: Format) -> String {
    let mut name = String::new();
    for c in book.metadata.title.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            name.push(c);
        } else if !name.ends_with('-') && !name.is_empty() {
            name.push('-');
        }
        if name.len() >= 60 {
            break;
        }
    }
    let name = name.trim_matches('-');
    format!("{}.{}", if name.is_empty() { "book" } else { name }, format.extension())
}

fn load(asset: &Asset, read: &AssetReader) -> Result<Vec<u8>, RenderError> {
    let bytes = read(asset).map_err(|_| RenderError::MissingAsset(asset.id.clone()))?;
    if sha256_hex(&bytes) != asset.sha256 {
        return Err(RenderError::Integrity(format!("image {} does not match its recorded hash", asset.id)));
    }
    Ok(bytes)
}

fn used_assets(book: &Book) -> Vec<&Asset> {
    let mut used = HashSet::new();
    for chapter in &book.chapters {
        walk_blocks(&chapter.blocks, &mut |b| {
            if let BlockKind::Figure { asset_id, .. } | BlockKind::Equation { asset_id: Some(asset_id), .. } =
                &b.kind
            {
                used.insert(asset_id.as_str());
            }
        });
    }
    book.assets.iter().filter(|a| used.contains(a.id.as_str())).collect()
}

struct Page<'a> {
    title: String,
    policy: String,
    head: String,
    toc: String,
    main: String,
    tail: String,
    body_class: &'a str,
    /// Holds every chapter, so the reader can choose between scrolling and turning chapters.
    whole: bool,
}

fn stylesheet(theme: &Theme) -> String {
    theme.css_variables() + READER_CSS + &formula_css()
}

fn csp_hash(content: &str) -> String {
    use sha2::Digest;
    let digest = sha2::Sha256::digest(content.as_bytes());
    format!("'sha256-{}'", base64::engine::general_purpose::STANDARD.encode(digest))
}

fn language(book: &Book) -> &str {
    if book.metadata.language.is_empty() { "und" } else { &book.metadata.language }
}

fn direction(book: &Book) -> &'static str {
    match book.metadata.language.split('-').next().unwrap_or_default() {
        "ar" | "he" | "fa" | "ur" | "yi" | "ps" | "sd" | "dv" => "rtl",
        _ => "ltr",
    }
}

fn page(book: &Book, p: &Page) -> String {
    // The book's language belongs on its content; the reader's own controls are English.
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
<meta http-equiv=\"Content-Security-Policy\" content=\"{policy}\">\n\
<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\n<meta name=\"generator\" content=\"METABIBLOS {version}\">\n\
<title>{title}</title>\n{head}</head>\n<body class=\"{class}\" data-book=\"{book_id}\">\n\
<a class=\"skip\" href=\"#content\">Skip to content</a>\n\
<header class=\"bar\"><button type=\"button\" id=\"toc-toggle\" aria-controls=\"toc\" aria-expanded=\"false\">Contents</button>\
<span class=\"bar-title\" lang=\"{lang}\">{book_title}</span>\
<button type=\"button\" id=\"search-toggle\" aria-controls=\"search\" aria-expanded=\"false\">Search</button>\
<button type=\"button\" id=\"settings-toggle\" aria-controls=\"settings\" aria-expanded=\"false\">Text</button></header>\n\
<div id=\"search\" class=\"panel\" role=\"search\" aria-label=\"Search this book\" hidden>\
<label for=\"q\">Search this book</label><input id=\"q\" type=\"search\" autocomplete=\"off\" spellcheck=\"false\">\
<p id=\"search-status\" role=\"status\"></p><ol id=\"results\"></ol></div>\n\
<div id=\"settings\" class=\"panel\" role=\"group\" aria-label=\"Text settings\" hidden>\
<div class=\"setting\"><span>Size</span><button type=\"button\" data-size=\"-1\" aria-label=\"Smaller text\">A−</button>\
<button type=\"button\" data-size=\"1\" aria-label=\"Larger text\">A+</button></div>\
<div class=\"setting\"><span>Line spacing</span><button type=\"button\" data-leading=\"-1\" aria-label=\"Tighter lines\">−</button>\
<button type=\"button\" data-leading=\"1\" aria-label=\"Looser lines\">+</button></div>\
{mode}<button type=\"button\" data-reset>Reset</button>\
<p class=\"keys\">Keys: <kbd>/</kbd> search, <kbd>t</kbd> contents, <kbd>←</kbd> <kbd>→</kbd> chapters, <kbd>Esc</kbd> close</p></div>\n\
<div class=\"layout\"><nav id=\"toc\" aria-label=\"Contents\" lang=\"{lang}\" dir=\"{dir}\">{toc}</nav>\n\
<main id=\"content\" tabindex=\"-1\" lang=\"{lang}\" dir=\"{dir}\">\n{main}</main></div>\n{tail}</body>\n</html>\n",
        policy = p.policy,
        mode = if p.whole {
            "<div class=\"setting\"><span>One chapter at a time</span><button type=\"button\" id=\"mode\" aria-pressed=\"false\">Off</button></div>"
        } else {
            ""
        },
        version = env!("CARGO_PKG_VERSION"),
        title = escape(&p.title),
        head = p.head,
        class = p.body_class,
        book_id = escape(&book.id),
        lang = language(book),
        dir = direction(book),
        book_title = escape(&book.metadata.title),
        toc = p.toc,
        main = p.main,
        tail = p.tail,
    )
}

/// Headings shown under a chapter in the contents: the two outermost levels it uses.
fn toc_headings(chapter: &Chapter) -> Vec<(&str, String)> {
    let mut all = vec![];
    for b in &chapter.blocks {
        if let BlockKind::Heading { level, .. } = &b.kind {
            all.push((*level, b.id.as_str(), own_text(b)));
        }
    }
    let top = all.iter().map(|h| h.0).min().unwrap_or(0);
    all.into_iter().filter(|h| h.0 <= top + 1 && !h.2.is_empty()).map(|h| (h.1, h.2)).collect()
}

fn toc(
    book: &Book,
    chapter_href: &dyn Fn(usize) -> String,
    current: Option<usize>,
    home: Option<&str>,
) -> String {
    let mut out = String::from("<ol>");
    if let Some(home) = home {
        let here = if current.is_none() { " aria-current=\"page\"" } else { "" };
        let _ = write!(out, "<li><a href=\"{home}\"{here}>Title page</a></li>");
    }
    let mut in_part = false;
    for (i, chapter) in book.chapters.iter().enumerate() {
        if let Some(part) = &chapter.part {
            if in_part {
                out.push_str("</ol></li>");
            }
            in_part = true;
            let _ = write!(out, "<li class=\"toc-part\"><span>{}</span><ol>", escape(part));
        }
        let page = chapter_href(i);
        let here = if current == Some(i) { " aria-current=\"page\"" } else { "" };
        let _ = write!(
            out,
            "<li><a href=\"{page}#{}\"{here}>{}</a>",
            escape(&chapter.id),
            escape(&chapter.title)
        );
        // A site page lists only its own subsections to stay short.
        let headings = if page.is_empty() || current == Some(i) { toc_headings(chapter) } else { vec![] };
        if !headings.is_empty() {
            out.push_str("<ol class=\"toc-sections\">");
            for (id, text) in headings {
                let _ = write!(out, "<li><a href=\"{page}#{}\">{}</a></li>", escape(id), escape(&text));
            }
            out.push_str("</ol>");
        }
        out.push_str("</li>");
    }
    if in_part {
        out.push_str("</ol></li>");
    }
    out.push_str("</ol>");
    out
}

fn title_page(book: &Book) -> String {
    let m = &book.metadata;
    let mut out = format!("<header class=\"title-page\"><h1>{}</h1>", escape(&m.title));
    if !m.authors.is_empty() {
        let _ = write!(out, "<p class=\"authors\">{}</p>", escape(&m.authors.join(", ")));
    }
    if let Some(d) = &m.description {
        let _ = write!(out, "<p>{}</p>", escape(d));
    }
    let facts: Vec<&str> = [&m.publisher, &m.rights].into_iter().filter_map(|v| v.as_deref()).collect();
    if !facts.is_empty() {
        let _ = write!(out, "<p class=\"rights\">{}</p>", escape(&facts.join(" · ")));
    }
    out.push_str("</header>\n");
    out
}

/// The whole book in one file that opens from disk with networking off.
pub fn single_html(book: &Book, theme: &Theme, read: &AssetReader) -> Result<String, RenderError> {
    let mut data = HashMap::new();
    let mut total = 0u64;
    for asset in used_assets(book) {
        total += asset.size * 4 / 3;
        if total > MAX_SINGLE_HTML {
            return Err(RenderError::TooLarge(total >> 20));
        }
        let encoded = base64::engine::general_purpose::STANDARD.encode(load(asset, read)?);
        data.insert(asset.id.as_str(), format!("data:{};base64,{encoded}", asset.mime));
    }
    let html = single(book, theme, &|a| data.get(a.id.as_str()).cloned().unwrap_or_default(), false)?;
    if html.len() as u64 > MAX_SINGLE_HTML {
        return Err(RenderError::TooLarge(html.len() as u64 >> 20));
    }
    Ok(html)
}

/// The whole book as a page inside the Studio. The framing page may replace the theme or restore a
/// place without a reload. It also hands over pictures when they come into view: the page makes no
/// requests of its own, because browsers may block those from a sandboxed frame.
pub fn preview_html(book: &Book, theme: &Theme) -> Result<String, RenderError> {
    // An empty picture that keeps the space free and names the real one.
    let empty = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg'/%3E";
    single(book, theme, &|asset| format!("{empty}#{}", asset.id), true)
}

/// Stylesheet and body class that `preview_html` accepts as a new theme.
pub fn preview_style(theme: &Theme) -> Result<(String, String), RenderError> {
    theme.validate()?;
    Ok((stylesheet(theme), theme.body_class()))
}

/// Talks to the framing page, which keeps the reader's place and settings because a sandboxed page
/// has no storage of its own.
const PREVIEW_JS: &str = r##"MBB.hook = function (name, value) { parent.postMessage({ mbb: name, value: value }, "*"); };
addEventListener("message", function (e) {
  if (e.source !== parent || !e.data) return;
  if (e.data.restore) MBB.restore(e.data.restore);
  if (typeof e.data.css !== "string") return;
  var at = document.elementFromPoint(innerWidth / 2, innerHeight / 2);
  var top = at && at.getBoundingClientRect().top;
  document.querySelector("style").textContent = e.data.css;
  var open = document.body.classList.contains("toc-open");
  document.body.className = e.data.bodyClass;
  document.body.classList.toggle("toc-open", open);
  MBB.themed();
  if (scrollY > 0 && at) scrollBy({ top: at.getBoundingClientRect().top - top, behavior: "instant" });
});
var shown = {};
var waiting = {};
function picture(img) {
  var id = img.src.split("#")[1];
  if (shown[id]) { img.src = shown[id]; return; }
  if (waiting[id]) { waiting[id].push(img); return; }
  waiting[id] = [img];
  parent.postMessage({ mbb: "picture", value: id }, "*");
}
addEventListener("message", function (e) {
  if (e.source !== parent || !e.data || !(e.data.bytes instanceof ArrayBuffer)) return;
  var id = e.data.picture;
  shown[id] = URL.createObjectURL(new Blob([e.data.bytes], { type: e.data.type }));
  (waiting[id] || []).forEach(function (img) { img.src = shown[id]; });
  delete waiting[id];
});
var near = new IntersectionObserver(function (entries) {
  entries.forEach(function (entry) {
    if (!entry.isIntersecting) return;
    near.unobserve(entry.target);
    picture(entry.target);
  });
}, { rootMargin: "1200px" });
document.querySelectorAll("main img").forEach(function (img) { near.observe(img); });
parent.postMessage({ mbb: "ready" }, "*");"##;

fn single(
    book: &Book,
    theme: &Theme,
    image: &dyn Fn(&Asset) -> String,
    preview: bool,
) -> Result<String, RenderError> {
    theme.validate()?;
    let places = Places { image, pages: HashMap::new() };
    let mut writer = Writer::new(book, &places, "", 2);
    writer.out = title_page(book);
    for chapter in &book.chapters {
        writer.chapter(chapter);
    }
    let css = stylesheet(theme);
    let mut scripts = csp_hash(READER_JS);
    let mut tail = format!("<script>{READER_JS}</script>\n");
    let mut styles = csp_hash(&css);
    let images = if preview { "data: blob:" } else { "data:" };
    if preview {
        let _ = write!(scripts, " {}", csp_hash(PREVIEW_JS));
        let _ = writeln!(tail, "<script>{PREVIEW_JS}</script>");
        styles = "'unsafe-inline'".into();
    }
    let html = page(
        book,
        &Page {
            title: book.metadata.title.clone(),
            policy: format!(
                "default-src 'none'; img-src {images}; style-src {styles}; script-src {scripts}; base-uri 'none'; form-action 'none'"
            ),
            head: format!("<style>{css}</style>\n"),
            toc: toc(book, &|_| String::new(), None, None),
            main: writer.out,
            tail,
            body_class: &theme.body_class(),
            whole: true,
        },
    );
    check_links(&[("", &html)])?;
    Ok(html)
}

fn chapter_file(index: usize) -> String {
    format!("chapter-{:03}.html", index + 1)
}

/// `[chapter title, page, [[block id, text], ...]]` per chapter, as a script so it loads on file://.
fn search_index(book: &Book) -> String {
    let index: Vec<serde_json::Value> = book
        .chapters
        .iter()
        .enumerate()
        .map(|(i, chapter)| {
            let mut entries = vec![];
            walk_blocks(&chapter.blocks, &mut |b| {
                let text = own_text(b);
                if !text.is_empty() {
                    entries.push(serde_json::json!([b.id, text]));
                }
            });
            serde_json::json!([chapter.title, chapter_file(i), entries])
        })
        .collect();
    let json = serde_json::to_string(&index).unwrap_or_else(|_| "[]".into());
    let safe = json.replace('<', "\\u003c").replace('\u{2028}', "\\u2028").replace('\u{2029}', "\\u2029");
    format!("window.MBB_INDEX={safe};\n")
}

/// One page per chapter plus shared assets, usable from disk or any static host.
pub fn site_files(
    book: &Book,
    theme: &Theme,
    read: &AssetReader,
) -> Result<Vec<(String, Vec<u8>)>, RenderError> {
    theme.validate()?;
    let mut pages: HashMap<&str, String> = HashMap::new();
    for (i, chapter) in book.chapters.iter().enumerate() {
        pages.insert(&chapter.id, chapter_file(i));
        walk_blocks(&chapter.blocks, &mut |b| {
            pages.insert(&b.id, chapter_file(i));
        });
    }
    let image = |a: &Asset| a.path.clone();
    let places = Places { image: &image, pages };
    let body_class = theme.body_class();
    // 'self' does not match file: URLs in every browser, so the scheme is listed as well.
    let policy = "default-src 'none'; img-src 'self' file:; style-src 'self' file:; script-src 'self' file:; base-uri 'none'; form-action 'none'";
    let shell = |title: String, current: Option<usize>, main: String| {
        page(
            book,
            &Page {
                title,
                policy: policy.into(),
                head: "<link rel=\"stylesheet\" href=\"reader.css\">\n".into(),
                toc: toc(book, &chapter_file, current, Some("index.html")),
                main,
                tail: "<script src=\"search-index.js\"></script>\n<script src=\"reader.js\"></script>\n"
                    .into(),
                body_class: &body_class,
                whole: false,
            },
        )
    };
    let link = |i: usize, rel: &str, label: &str| {
        format!(
            "<a rel=\"{rel}\" href=\"{}\"><span>{label}</span> {}</a>",
            chapter_file(i),
            escape(&book.chapters[i].title)
        )
    };
    let mut html = vec![(
        "index.html".to_owned(),
        shell(
            book.metadata.title.clone(),
            None,
            title_page(book)
                + "<nav class=\"pager\" aria-label=\"Chapter\">"
                + &link(0, "next", "Start")
                + "</nav>\n",
        ),
    )];
    for (i, chapter) in book.chapters.iter().enumerate() {
        let file = chapter_file(i);
        let mut writer = Writer::new(book, &places, &file, 1);
        writer.chapter(chapter);
        writer.out.push_str("<nav class=\"pager\" aria-label=\"Chapter\">");
        if i > 0 {
            writer.out.push_str(&link(i - 1, "prev", "Previous"));
        }
        if i + 1 < book.chapters.len() {
            writer.out.push_str(&link(i + 1, "next", "Next"));
        }
        writer.out.push_str("</nav>\n");
        html.push((file, shell(format!("{} — {}", chapter.title, book.metadata.title), Some(i), writer.out)));
    }
    check_links(&html.iter().map(|(n, h)| (n.as_str(), h.as_str())).collect::<Vec<_>>())?;
    let mut files: Vec<(String, Vec<u8>)> = html.into_iter().map(|(n, h)| (n, h.into_bytes())).collect();
    files.push(("reader.css".into(), stylesheet(theme).into_bytes()));
    files.push(("reader.js".into(), READER_JS.into()));
    files.push(("search-index.js".into(), search_index(book).into_bytes()));
    let mut seen = HashSet::new();
    for asset in used_assets(book) {
        if seen.insert(&asset.path) {
            files.push((asset.path.clone(), load(asset, read)?));
        }
    }
    Ok(files)
}

fn site_zip(book: &Book, theme: &Theme, read: &AssetReader) -> Result<Vec<u8>, RenderError> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
    for (name, bytes) in site_files(book, theme, read)? {
        // The default timestamp is fixed, so equal input gives equal bytes.
        let method = if name.starts_with("assets/") {
            zip::CompressionMethod::Stored
        } else {
            zip::CompressionMethod::Deflated
        };
        zip.start_file(name, SimpleFileOptions::default().compression_method(method))?;
        zip.write_all(&bytes)?;
    }
    Ok(zip.finish()?.into_inner())
}

/// Every internal link must land on an element that exists in the output.
fn check_links(pages: &[(&str, &str)]) -> Result<(), RenderError> {
    fn values<'a>(html: &'a str, attr: &'a str) -> impl Iterator<Item = &'a str> {
        html.split(attr).skip(1).filter_map(|rest| rest.split('"').next())
    }
    let ids: HashMap<&str, HashSet<&str>> =
        pages.iter().map(|(name, html)| (*name, values(html, " id=\"").collect())).collect();
    for (name, html) in pages {
        for href in values(html, " href=\"").filter(|h| !is_safe_external_href(h) && *h != "reader.css") {
            let (file, id) = href.split_once('#').unwrap_or((href, ""));
            let file = if file.is_empty() { name } else { file };
            if !ids.get(file).is_some_and(|ids| id.is_empty() || ids.contains(id)) {
                return Err(RenderError::Integrity(format!("broken internal link {href:?}")));
            }
        }
    }
    Ok(())
}
