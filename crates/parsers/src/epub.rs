use std::{
    collections::{HashMap, HashSet},
    io::{Cursor, Read},
};

use metabiblos_model::*;
use zip::ZipArchive;

use crate::{
    ParseError,
    context::*,
    html::Converter,
    links::*,
    title_from,
    xml::{self, Element},
};

struct Package<'a> {
    zip: ZipArchive<Cursor<&'a [u8]>>,
    remaining: u64,
}

fn malformed(message: impl Into<String>) -> ParseError {
    ParseError::new("MALFORMED_EPUB", message)
}

impl<'a> Package<'a> {
    /// Checks every entry before anything is decompressed.
    fn open(bytes: &'a [u8], limits: &Limits) -> Result<Self, ParseError> {
        let unsafe_archive = |m: String| ParseError::new("UNSAFE_ARCHIVE", m);
        let declared = declared_entries(bytes);
        if declared.is_some_and(|n| n > limits.entries) {
            return Err(ParseError::new(
                "ARCHIVE_LIMIT",
                format!("The archive has more than {} files.", limits.entries),
            ));
        }
        let mut zip = ZipArchive::new(Cursor::new(bytes))
            .map_err(|e| malformed(format!("The ZIP container is damaged: {e}")))?;
        if zip.len() > limits.entries {
            return Err(ParseError::new(
                "ARCHIVE_LIMIT",
                format!("The archive has more than {} files.", limits.entries),
            ));
        }
        // The zip crate silently merges entries that share a name.
        if declared.is_some_and(|n| n != 0xFFFF && n != zip.len()) {
            return Err(unsafe_archive("The archive lists the same file name twice.".into()));
        }
        let mut total = 0u64;
        let mut names = HashSet::new();
        for i in 0..zip.len() {
            let entry =
                zip.by_index_raw(i).map_err(|e| malformed(format!("Unreadable archive entry: {e}")))?;
            let name = entry
                .name()
                .map_err(|_| malformed("The archive contains an unreadable file name."))?
                .into_owned();
            let shown = clip(&name);
            let bad_path = name.starts_with('/')
                || name.contains(['\\', '\0'])
                || name.split('/').any(|p| p == "..")
                || name.get(1..2) == Some(":");
            if bad_path {
                return Err(unsafe_archive(format!("The archive contains an unsafe path: {shown}")));
            }
            if entry.unix_mode().is_some_and(|m| m & 0o170_000 == 0o120_000) {
                return Err(unsafe_archive(format!("The archive contains a symbolic link: {shown}")));
            }
            if entry.encrypted() {
                return Err(ParseError::new(
                    "UNSUPPORTED_ENCRYPTED_INPUT",
                    "This archive is password protected.",
                ));
            }
            if !names.insert(name.to_lowercase()) {
                return Err(unsafe_archive(format!("The archive contains clashing file names: {shown}")));
            }
            total = total.saturating_add(entry.size());
        }
        if total > limits.expanded_bytes {
            return Err(ParseError::new(
                "ARCHIVE_LIMIT",
                format!("The archive expands past the {} MiB limit.", limits.expanded_bytes >> 20),
            ));
        }
        Ok(Self { zip, remaining: limits.expanded_bytes })
    }

    fn has(&self, path: &str) -> bool {
        self.zip.index_for_name(path).is_some()
    }

    /// Declared sizes can lie, so real output is counted against the budget too.
    fn read(&mut self, path: &str) -> Result<Vec<u8>, ParseError> {
        let entry = self
            .zip
            .by_name(path)
            .map_err(|_| malformed(format!("{} is missing from the package or unreadable.", clip(path))))?;
        let mut out = vec![];
        entry
            .take(self.remaining + 1)
            .read_to_end(&mut out)
            .map_err(|_| malformed(format!("{} is damaged.", clip(path))))?;
        if out.len() as u64 > self.remaining {
            return Err(ParseError::new("ARCHIVE_LIMIT", "The archive expands past the size limit."));
        }
        self.remaining -= out.len() as u64;
        Ok(out)
    }
}

/// Entry count from the end-of-central-directory record.
fn declared_entries(bytes: &[u8]) -> Option<usize> {
    let from = bytes.len().saturating_sub(65_557);
    let at = from + bytes[from..].windows(4).rposition(|w| w == b"PK\x05\x06")?;
    let count = bytes.get(at + 10..at + 12)?;
    Some(usize::from(u16::from_le_bytes([count[0], count[1]])))
}

fn decode(im: &mut Importer, bytes: &[u8], path: &str) -> String {
    let utf16 = |big: bool| {
        let units =
            bytes[2..].as_chunks::<2>().0.iter().map(|p| {
                if big { u16::from_be_bytes([p[0], p[1]]) } else { u16::from_le_bytes([p[0], p[1]]) }
            });
        char::decode_utf16(units).map(|c| c.unwrap_or('\u{fffd}')).collect::<String>()
    };
    if bytes.starts_with(&[0xFF, 0xFE]) {
        return utf16(false);
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        return utf16(true);
    }
    let text = String::from_utf8_lossy(bytes);
    if matches!(text, std::borrow::Cow::Owned(_)) {
        im.warn(
            "ENCODING_REPAIRED",
            format!("{} is not valid UTF-8; unreadable characters show as \u{fffd}.", clip(path)),
            "Check this chapter against the source.",
        );
    }
    text.trim_start_matches('\u{feff}').to_owned()
}

/// Resolves `href` against the file that contains it, staying inside the package.
fn join(base: &str, href: &str) -> Option<String> {
    let href = percent_decode(href.split(['#', '?']).next().unwrap_or_default());
    if href.is_empty() {
        return Some(base.to_owned());
    }
    if href.contains(':') || href.starts_with('/') {
        return None;
    }
    let mut parts: Vec<&str> = base.split('/').collect();
    parts.pop();
    for part in href.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            p => parts.push(p),
        }
    }
    Some(parts.join("/"))
}

fn check_encryption(package: &mut Package, im: &mut Importer) -> Result<(), ParseError> {
    let drm = || {
        ParseError::new(
            "UNSUPPORTED_ENCRYPTED_INPUT",
            "This book is encrypted or protected by DRM. Metabiblos does not remove protection; use a DRM-free copy.",
        )
    };
    if package.has("META-INF/rights.xml") || package.has("META-INF/license.lcpl") {
        return Err(drm());
    }
    if package.has("META-INF/encryption.xml") {
        let bytes = package.read("META-INF/encryption.xml")?;
        let text = decode(im, &bytes, "META-INF/encryption.xml");
        let root = xml::parse(&text, "encryption.xml")?;
        // Font obfuscation is not content protection, and fonts are not imported anyway.
        let only_fonts = root.find_all("EncryptedData").iter().all(|data| {
            data.find("EncryptionMethod").and_then(|m| m.attr("Algorithm")).is_some_and(|a| {
                a == "http://www.idpf.org/2008/embedding" || a == "http://ns.adobe.com/pdf/enc#RC"
            })
        });
        if !only_fonts {
            return Err(drm());
        }
    }
    Ok(())
}

struct Item {
    path: String,
    media: String,
    properties: String,
}

pub(crate) fn parse(im: &mut Importer, bytes: &[u8]) -> Result<(Metadata, Vec<Chapter>), ParseError> {
    im.progress("open", 0.05);
    let limits = im.limits;
    let mut package = Package::open(bytes, &limits)?;
    if !package.has("META-INF/container.xml") {
        return Err(ParseError::new(
            "UNSUPPORTED_FORMAT",
            "This ZIP file is not an EPUB (META-INF/container.xml is missing).",
        ));
    }
    check_encryption(&mut package, im)?;
    let container = package.read("META-INF/container.xml")?;
    let container = xml::parse(&decode(im, &container, "container.xml"), "container.xml")?;
    let opf_path = container
        .find("rootfile")
        .and_then(|r| r.attr("full-path"))
        .and_then(|p| join("", p))
        .ok_or_else(|| malformed("container.xml does not name a package file."))?;
    let opf = package.read(&opf_path)?;
    let opf = xml::parse(&decode(im, &opf, &opf_path), "The package file")?;

    let mut items: HashMap<&str, Item> = HashMap::new();
    for item in opf.find("manifest").map(|m| m.find_all("item")).unwrap_or_default() {
        let (Some(id), Some(href)) = (item.attr("id"), item.attr("href")) else { continue };
        let Some(path) = join(&opf_path, href) else {
            im.warn("REMOTE_RESOURCE_SKIPPED", format!("{} is outside the package.", clip(href)), "");
            continue;
        };
        let get = |n| item.attr(n).unwrap_or_default().to_owned();
        items.insert(id, Item { path, media: get("media-type"), properties: get("properties") });
    }
    let spine = opf.find("spine").ok_or_else(|| malformed("The package has no reading order (spine)."))?;
    let refs = spine.find_all("itemref");
    if refs.is_empty() {
        return Err(malformed("The reading order (spine) is empty."));
    }

    let titles = toc(&mut package, im, &items, spine)?;
    let mut chapters: Vec<Chapter> = vec![];
    let mut anchors: HashMap<String, String> = HashMap::new();
    let mut footnotes: HashSet<String> = HashSet::new();
    let mut visited = HashSet::new();
    let total = refs.len();
    for (index, itemref) in refs.iter().enumerate() {
        im.progress("parse", 0.1 + 0.8 * index as f32 / total as f32);
        let Some(item) = itemref.attr("idref").and_then(|id| items.get(id)) else {
            im.warn("SPINE_ITEM_MISSING", format!("Reading-order entry {} has no file.", index + 1), "");
            continue;
        };
        if !visited.insert(item.path.clone()) {
            continue;
        }
        if item.properties.split_whitespace().any(|p| p == "nav") {
            im.report(
                Severity::Info,
                "NAV_SKIPPED",
                "The book's own contents page was replaced by generated navigation.",
                "",
            );
            continue;
        }
        if !matches!(item.media.as_str(), "application/xhtml+xml" | "text/html" | "") {
            im.warn(
                "SPINE_ITEM_UNSUPPORTED",
                format!("{} ({}) cannot be converted.", clip(&item.path), clip(&item.media)),
                "",
            );
            continue;
        }
        if !package.has(&item.path) {
            im.warn(
                "SPINE_ITEM_MISSING",
                format!("{} is listed in the reading order but is not in the package.", clip(&item.path)),
                "The book is incomplete; find an undamaged copy.",
            );
            continue;
        }
        let raw = package.read(&item.path)?;
        let html = decode(im, &raw, &item.path);
        let mut provenance = im.native();
        provenance.path = Some(item.path.clone());
        let package_cell = std::cell::RefCell::new(&mut package);
        let load = |im: &mut Importer, src: &str| {
            let path = match join(&item.path, src) {
                Some(p) if !src.starts_with("data:") => p,
                _ => return im.load_image(src),
            };
            let mut package = package_cell.borrow_mut();
            match package.has(&path).then(|| package.read(&path)) {
                Some(Ok(bytes)) => im.add_image(&path, bytes),
                Some(Err(e)) => {
                    im.warn("IMAGE_UNREADABLE", e.message, "");
                    None
                }
                None => {
                    im.warn("IMAGE_MISSING", format!("{} is not in the package.", clip(&path)), "");
                    None
                }
            }
        };
        let mut converter = Converter::new(im, &load, provenance.clone(), &item.path);
        let mut blocks = converter.convert(&html);
        let pending = converter.take_pending();
        let found = std::mem::take(&mut converter.anchors);
        footnotes.extend(std::mem::take(&mut converter.footnotes));
        if blocks.is_empty() {
            im.report(
                Severity::Info,
                "EMPTY_SECTION",
                format!("{} has no readable content.", clip(&item.path)),
                "",
            );
            continue;
        }
        let id = new_id();
        let mut remap = None;
        let heading = blocks.iter().find(|b| matches!(b.kind, BlockKind::Heading { .. })).map(own_text);
        let title = titles
            .get(&item.path)
            .cloned()
            .or(heading)
            .filter(|t| !t.trim().is_empty())
            .unwrap_or_else(|| format!("Section {}", chapters.len() + 1));
        // The chapter title is rendered by the reader; do not repeat it as the first block.
        if let Some(first) = blocks.first()
            && matches!(first.kind, BlockKind::Heading { .. })
            && own_text(first).trim().eq_ignore_ascii_case(title.trim())
        {
            remap = Some(blocks.remove(0).id);
        }
        for (anchor, block) in found {
            let target = if remap.as_ref() == Some(&block) { id.clone() } else { block };
            anchors.insert(format!("{}#{anchor}", item.path), target);
        }
        for anchor in pending {
            anchors.entry(format!("{}#{anchor}", item.path)).or_insert_with(|| id.clone());
        }
        anchors.insert(item.path.clone(), id.clone());
        chapters.push(Chapter { id, title, part: None, blocks, provenance: vec![provenance] });
    }
    renumber_notes(&mut chapters, &footnotes);

    // Pending hrefs look like "<containing path>#frag" or a package-relative href; the latter
    // needs its containing file, so resolve chapter by chapter.
    let mut dropped = 0;
    for chapter in &mut chapters {
        let base = chapter.provenance.first().and_then(|p| p.path.clone()).unwrap_or_default();
        dropped += resolve(std::slice::from_mut(chapter), &|raw| {
            let (file, fragment) =
                raw.split_once('#').map_or((raw, None), |(f, a)| (f, Some(percent_decode(a))));
            let path = if file == base { Some(base.clone()) } else { join(&base, file) };
            let Some(path) = path else { return Target::Drop };
            let target = fragment
                .filter(|f| !f.is_empty())
                .and_then(|f| anchors.get(&format!("{path}#{f}")))
                .or_else(|| anchors.get(&path));
            match target {
                Some(id) if footnotes.contains(id) => Target::Footnote(id.clone()),
                Some(id) => Target::Href(format!("#{id}")),
                None => Target::Drop,
            }
        });
    }
    if dropped > 0 {
        im.warn(
            "LINKS_DROPPED",
            format!("{dropped} link(s) point outside the converted book or use an unsafe address. Their text was kept."),
            "",
        );
    }
    if items.values().any(|i| i.media.contains("css")) {
        im.report(
            Severity::Info,
            "PUBLISHER_STYLES_IGNORED",
            "The book's own stylesheets and fonts are not applied; the chosen theme is used instead.",
            "",
        );
    }
    Ok((metadata(&opf, im.filename), chapters))
}

fn metadata(opf: &Element, filename: &str) -> Metadata {
    let empty = Element::default();
    let meta = opf.find("metadata").unwrap_or(&empty);
    let first = |name: &str| meta.find(name).map(Element::trimmed).filter(|t| !t.is_empty());
    let language = first("language").unwrap_or_default().replace('_', "-");
    Metadata {
        title: first("title").unwrap_or_else(|| title_from(filename)),
        language: if language.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            language
        } else {
            String::new()
        },
        authors: meta.find_all("creator").iter().map(|e| e.trimmed()).filter(|t| !t.is_empty()).collect(),
        publisher: first("publisher"),
        rights: first("rights"),
        description: first("description"),
    }
}

/// Chapter titles by file path, from the EPUB 3 nav document or the EPUB 2 NCX.
fn toc(
    package: &mut Package,
    im: &mut Importer,
    items: &HashMap<&str, Item>,
    spine: &Element,
) -> Result<HashMap<String, String>, ParseError> {
    let mut titles = HashMap::new();
    let nav = items.values().find(|i| i.properties.split_whitespace().any(|p| p == "nav"));
    if let Some(item) = nav.filter(|i| package.has(&i.path)) {
        let raw = package.read(&item.path)?;
        let dom = scraper::Html::parse_document(&decode(im, &raw, &item.path));
        let is_toc = |e: &scraper::ElementRef| {
            e.value().name() == "nav"
                && e.attr("epub:type").is_none_or(|t| t.split_whitespace().any(|t| t == "toc"))
        };
        if let Some(nav) = dom.root_element().descendent_elements().find(is_toc) {
            for a in nav.descendent_elements().filter(|e| e.value().name() == "a") {
                if let Some(path) = a.attr("href").and_then(|h| join(&item.path, h)) {
                    let text = a.text().collect::<String>();
                    titles
                        .entry(path)
                        .or_insert_with(|| text.split_whitespace().collect::<Vec<_>>().join(" "));
                }
            }
        }
    }
    let ncx = spine.attr("toc").and_then(|id| items.get(id)).filter(|i| package.has(&i.path));
    if titles.is_empty()
        && let Some(item) = ncx
    {
        let raw = package.read(&item.path)?;
        let root = xml::parse(&decode(im, &raw, &item.path), "The NCX contents file")?;
        for point in root.find_all("navPoint") {
            let label = point.find("navLabel").and_then(|l| l.find("text")).map(Element::trimmed);
            let path = point.find("content").and_then(|c| c.attr("src")).and_then(|h| join(&item.path, h));
            if let (Some(label), Some(path)) = (label, path) {
                titles.entry(path).or_insert(label);
            }
        }
    }
    titles.retain(|_, t| !t.is_empty());
    Ok(titles)
}

/// Labels are assigned per chapter while converting; make them unique across the book.
fn renumber_notes(chapters: &mut [Chapter], notes: &HashSet<String>) {
    let mut n = 0;
    for chapter in chapters {
        walk_blocks_mut(&mut chapter.blocks, &mut |b| {
            if notes.contains(&b.id)
                && let BlockKind::Footnote { label, .. } = &mut b.kind
            {
                n += 1;
                *label = n.to_string();
            }
        });
    }
}
