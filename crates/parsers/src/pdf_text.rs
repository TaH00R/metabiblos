//! Reads positioned text from PDF pages. Everything about layout lives in `pdf.rs`.

use std::{
    collections::HashMap,
    panic::{AssertUnwindSafe, catch_unwind, resume_unwind},
    time::{Duration, Instant},
};

use hayro_interpret::{
    BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps, InterpreterCache,
    InterpreterSettings, SoftMask, TransformExt,
    font::{Glyph as PdfGlyph, GlyphRun, OutlineGlyph},
    hayro_cmap::{BfString, WritingMode},
    interpret_page,
    kurbo::{Affine, BezPath, Rect},
};
use hayro_syntax::{
    Pdf,
    object::{Array, Dict, MaybeRef, Object, ObjectIdentifier, String as PdfString},
};
use unicode_normalization::UnicodeNormalization;

/// One page may not use up the time limit of the whole book.
const PAGE_TIME: Duration = Duration::from_secs(8);
const PAGE_GLYPHS: usize = 400_000;

#[derive(Debug, Clone, Copy)]
pub(crate) struct Glyph {
    /// Byte offset in the line's text.
    pub start: usize,
    /// Advance width in thousandths of the font size.
    pub width: i32,
}

#[derive(Debug, Clone)]
pub(crate) struct Line {
    pub text: String,
    pub glyphs: Vec<Glyph>,
    pub page: u32,
    /// Quarter turns clockwise from left-to-right text. Coordinates are in the turned frame.
    pub turn: u8,
    pub x0: f64,
    pub x1: f64,
    /// Baseline, measured down from the top of the page.
    pub y: f64,
    pub size: f64,
    /// Entirely set in a fixed-width font.
    pub code: bool,
    /// Every letter is bold.
    pub bold: bool,
    /// Joined from pieces that stand apart, such as table cells.
    pub gapped: bool,
}

pub(crate) struct Page {
    pub number: u32,
    pub width: f64,
    pub height: f64,
    pub rotated: bool,
    pub has_images: bool,
    /// Stopped early by damage or the time limit. Lines read before that are kept.
    pub failed: bool,
    /// Has text, but the file does not say which characters most of it stands for.
    pub unreadable: bool,
    /// Some letters were worked out from character codes because the font does not name them.
    pub guessed: bool,
}

struct Char {
    text: String,
    x0: f64,
    x1: f64,
    y: f64,
    size: f64,
    width: i32,
    turn: u8,
    bold: bool,
    /// Character code of a glyph the font does not name.
    code: Option<u32>,
}

/// Panic payload that stops the interpreter from inside a drawing callback.
struct Stop;

struct Collector {
    base: Affine,
    width: f64,
    height: f64,
    chars: Vec<Char>,
    seen: HashMap<(String, i64, i64), (f64, f64)>,
    has_images: bool,
    deadline: Instant,
}

impl Collector {
    fn tick(&self) {
        if self.chars.len() > PAGE_GLYPHS || Instant::now() > self.deadline {
            resume_unwind(Box::new(Stop));
        }
    }

    fn add(&mut self, glyph: &PdfGlyph<'_>, transform: Affine, vertical: bool, bold: bool) {
        let [a, b, c, d, x, y] = transform.as_coeffs();
        let size = c.hypot(d) * 1000.0;
        let mut across = a.hypot(b) * 1000.0;
        let advance = match glyph {
            PdfGlyph::Outline(g) => {
                // Substitute fonts are stretched to fit; the advance already accounts for that.
                if (across / size - 1.0).abs() > 0.01 && g.font_data().is_none() {
                    across = size;
                }
                g.advance_width().unwrap_or(500.0)
            }
            PdfGlyph::Type3(g) => g.advance_width().unwrap_or(500.0),
        };
        let mut advance = f64::from(advance);
        if ![x, y, size, across, advance].iter().all(|v| v.is_finite()) || size < 0.5 || across <= 0.0 {
            return;
        }
        if x < -size || y < -size || x > self.width + size || y > self.height + size {
            return;
        }
        let raw = match glyph.as_unicode() {
            Some(BfString::Char(c)) => c.to_string(),
            Some(BfString::String(s)) => s,
            None => "\u{fffd}".into(),
        };
        let code = (raw == "\u{fffd}").then(|| glyph.char_code());
        let mut text = String::new();
        for c in raw.chars().filter(|c| !c.is_control()) {
            match c {
                '\u{a0}' | '\u{2000}'..='\u{200a}' | '\u{3000}' => text.push(' '),
                '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{feff}' => {}
                // Ligatures and Arabic or Hebrew presentation forms stand for ordinary letters.
                '\u{fb00}'..='\u{fdff}' | '\u{fe70}'..='\u{fefc}' => text.extend([c].into_iter().nfkc()),
                c => text.push(c),
            }
        }
        if text.is_empty() {
            return;
        }
        // PostScript drivers sometimes mirror the text matrix; only the direction of travel matters.
        let (dx, dy) = if vertical {
            advance = 1000.0;
            (-c, -d)
        } else {
            (a, b)
        };
        let turn = if dx.abs() >= dy.abs() {
            if dx >= 0.0 { 0 } else { 2 }
        } else if dy > 0.0 {
            1
        } else {
            3
        };
        let (x, y) = match turn {
            0 => (x, y),
            1 => (y, self.width - x),
            2 => (self.width - x, self.height - y),
            _ => (self.height - y, x),
        };
        // Fake bold and outlined text draw the same letter twice in one place.
        if !text.trim().is_empty() && code.is_none() {
            let cell = size * 0.15;
            let at = ((x / cell).round() as i64, (y / cell).round() as i64);
            for i in -1..=1 {
                for j in -1..=1 {
                    let near = self.seen.get(&(text.clone(), at.0 + i, at.1 + j));
                    if near.is_some_and(|(px, py)| (px - x).abs() < cell && (py - y).abs() < cell) {
                        return;
                    }
                }
            }
            self.seen.insert((text.clone(), at.0, at.1), (x, y));
        }
        self.chars.push(Char {
            text,
            x0: x,
            x1: x + advance / 1000.0 * across,
            y,
            size,
            width: advance.round() as i32,
            turn,
            bold,
            code,
        });
    }
}

fn is_bold(glyph: &OutlineGlyph) -> bool {
    let Some(font) = glyph.font_data() else { return false };
    let name = font.postscript_name.unwrap_or_default().to_ascii_lowercase();
    font.weight.is_some_and(|w| w >= 600)
        || ["bold", "black", "heavy", "demi", "cmbx", "-bd"].iter().any(|n| name.contains(n))
}

impl<'a> Device<'a> for Collector {
    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, _: &DrawMode) {
        self.tick();
    }
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'a>>, _: BlendMode, _: bool, _: bool) {}
    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, _: &DrawMode) {
        self.tick();
        let vertical = matches!(run.writing_mode(), WritingMode::Vertical);
        // A run is set in one font, so its first glyph speaks for all.
        let bold = matches!(run.glyphs().first().map(|g| &**g), Some(PdfGlyph::Outline(g)) if is_bold(g));
        for glyph in run.glyphs() {
            self.add(glyph, props.transform * glyph.transform(), vertical, bold);
        }
    }
    fn draw_image(&mut self, _: Image<'a, '_>, props: ImageDrawProps<'a>) {
        self.tick();
        // Rules and bullets are often tiny images; they are not pictures.
        let area = props.transform.determinant().abs();
        self.has_images |= area > self.width * self.height * 0.01 || area <= 1.0;
    }
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}

pub(crate) fn read_page(pdf: &Pdf, index: usize) -> (Page, Vec<Line>) {
    let number = index as u32 + 1;
    let mut out = Page {
        number,
        width: 0.0,
        height: 0.0,
        rotated: false,
        has_images: false,
        failed: true,
        unreadable: false,
        guessed: false,
    };
    let page = &pdf.pages()[index];
    let (width, height) = page.render_dimensions();
    let mut collector = Collector {
        base: page.initial_transform(true).to_kurbo(),
        width: f64::from(width),
        height: f64::from(height),
        chars: vec![],
        seen: HashMap::new(),
        has_images: false,
        deadline: Instant::now() + PAGE_TIME,
    };
    let result = catch_unwind(AssertUnwindSafe(|| {
        let cache = InterpreterCache::new();
        let bounds = Rect::new(0.0, 0.0, collector.width, collector.height);
        let mut context =
            Context::new(collector.base, bounds, &cache, pdf.xref(), InterpreterSettings::default());
        interpret_page(page, &mut context, &mut collector);
    }));
    out.width = collector.width;
    out.height = collector.height;
    out.has_images = collector.has_images;
    out.failed = result.is_err();
    out.guessed = name_unknown(&mut collector.chars);
    let visible = collector.chars.iter().filter(|c| !c.text.trim().is_empty()).count();
    let unknown = collector.chars.iter().filter(|c| c.code.is_some()).count();
    out.unreadable = unknown >= 10 && unknown * 2 > visible;
    if out.unreadable {
        return (out, vec![]);
    }
    let mut lines = assemble(collector.chars, number);
    // The most common direction is the page's own; anything else is a side note.
    let mut weight = [0usize; 4];
    lines.iter().for_each(|l| weight[usize::from(l.turn)] += l.text.len());
    let main = (0..4u8).max_by_key(|t| (weight[usize::from(*t)], 4 - t)).unwrap_or(0);
    if main % 2 == 1 {
        std::mem::swap(&mut out.width, &mut out.height);
    }
    out.rotated = main != 0;
    for line in &mut lines {
        line.turn = (line.turn + 4 - main) % 4;
    }
    lines.sort_by_key(|l| l.turn);
    (out, lines)
}

/// Older TeX files and some converters leave out letter names, but the codes often still follow
/// ASCII, or glyph order in a TrueType font (29 lower). Accepted only if the result reads like
/// language; otherwise the glyphs stay unknown.
fn name_unknown(chars: &mut [Char]) -> bool {
    let tex = |code: u32| -> Option<&'static str> {
        Some(match code {
            0x0b => "ff",
            0x0c => "fi",
            0x0d => "fl",
            0x0e => "ffi",
            0x0f => "ffl",
            0x22 => "”",
            0x5c => "“",
            0x7b => "–",
            0x7c => "—",
            _ => return None,
        })
    };
    let ascii = |code: u32| char::from_u32(code).filter(|c| (' '..='~').contains(c)).map(String::from);
    let as_tex = |code: u32| tex(code).map(String::from).or_else(|| ascii(code));
    let as_glyph_order = |code: u32| ascii(code.checked_add(29)?);
    for name in [&as_tex as &dyn Fn(u32) -> Option<String>, &as_glyph_order] {
        let guess: String = chars.iter().filter_map(|c| name(c.code?)).collect();
        if reads_like_language(&guess) {
            for c in chars.iter_mut() {
                if let Some(text) = c.code.and_then(name) {
                    c.text = text;
                    c.code = None;
                }
            }
            return true;
        }
    }
    false
}

fn reads_like_language(text: &str) -> bool {
    let visible = text.chars().filter(|c| !c.is_whitespace()).count();
    let letters: Vec<char> = text.chars().filter(char::is_ascii_alphabetic).collect();
    let share = |set: &str| letters.iter().filter(|c| set.contains(c.to_ascii_lowercase())).count() * 100;
    let n = letters.len();
    n >= 40
        && n * 100 >= visible * 65
        && (28 * n..=50 * n).contains(&share("aeiou"))
        && share("etaoinsrl") >= 58 * n
        && share("qxzj") <= 5 * n
}

fn is_rtl(c: char) -> bool {
    matches!(c, '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{fefc}')
}

/// Joins characters drawn next to each other into runs.
fn assemble(chars: Vec<Char>, page: u32) -> Vec<Line> {
    let mut runs: Vec<Vec<Char>> = vec![];
    // Extent of the open run.
    let (mut left, mut right) = (0.0f64, 0.0f64);
    for c in chars {
        if let Some(run) = runs.last_mut()
            && let Some(last) = run.last()
        {
            let size = last.size.max(c.size);
            let level = last.turn == c.turn && (c.y - last.y).abs() <= size * 0.5;
            let gap = c.x0 - right;
            let onward = gap > -size * 0.6 && gap < size * 1.2;
            // Right-to-left text is drawn either way round.
            let backward = c.text.chars().any(|c| is_rtl(c) || c == ' ')
                && (left - c.x1).abs() < size * 1.2
                && run.iter().any(|c| c.text.chars().any(is_rtl));
            if level && (onward || backward) {
                left = left.min(c.x0);
                right = right.max(c.x1);
                run.push(c);
                continue;
            }
        }
        if !c.text.trim().is_empty() {
            (left, right) = (c.x0, c.x1);
            runs.push(vec![c]);
        }
    }
    runs.into_iter().map(|run| line(run, page)).collect()
}

fn line(mut run: Vec<Char>, page: u32) -> Line {
    let strong = |c: &Char| c.text.chars().any(is_rtl);
    let rtl = run.iter().filter(|c| strong(c)).count() * 2
        > run.iter().filter(|c| c.text.chars().any(char::is_alphabetic)).count();
    if rtl {
        // Put characters in reading order: right to left, with numbers and Latin words turned back.
        run.sort_by(|a, b| b.x0.total_cmp(&a.x0));
        let ltr = |c: &Char| !strong(c) && c.text.chars().any(char::is_alphanumeric);
        let mut i = 0;
        while i < run.len() {
            let mut end = i;
            for (j, c) in run.iter().enumerate().skip(i) {
                if strong(c) {
                    break;
                }
                if ltr(c) {
                    end = j + 1;
                }
            }
            if ltr(&run[i]) && end > i {
                run[i..end].reverse();
                i = end;
            } else {
                i += 1;
            }
        }
    }
    let mut out = Line {
        text: String::new(),
        glyphs: Vec::with_capacity(run.len()),
        page,
        turn: run[0].turn,
        x0: f64::INFINITY,
        x1: 0.0,
        y: run[0].y,
        size: 0.0,
        code: false,
        bold: run.iter().all(|c| c.bold || !c.text.chars().any(char::is_alphabetic)),
        gapped: false,
    };
    let mut previous: Option<&Char> = None;
    for c in &run {
        if let Some(p) = previous {
            let gap = (c.x0 - p.x1).max(p.x0 - c.x1);
            if gap > c.size.max(p.size) * 0.11 && !out.text.ends_with(' ') && !c.text.starts_with(' ') {
                out.text.push(' ');
            }
        }
        out.glyphs.push(Glyph { start: out.text.len(), width: c.width });
        out.text.push_str(&c.text);
        out.x0 = out.x0.min(c.x0);
        if !c.text.trim().is_empty() {
            out.x1 = out.x1.max(c.x1);
        }
        // Raised and lowered marks are smaller; the line's own size and baseline are the largest's.
        if c.size > out.size * 1.05 {
            (out.size, out.y) = (c.size, c.y);
        }
        previous = Some(c);
    }
    out
}

pub(crate) fn text(bytes: &[u8]) -> Option<String> {
    let units = |rest: &[u8], read: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = rest.as_chunks::<2>().0.iter().map(|p| read(*p)).collect();
        String::from_utf16_lossy(&units)
    };
    let text = if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        units(rest, u16::from_be_bytes)
    } else if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        units(rest, u16::from_le_bytes)
    } else if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        String::from_utf8_lossy(rest).into_owned()
    } else {
        bytes.iter().map(|b| char::from(*b)).collect()
    };
    let text: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    (!text.is_empty()).then_some(text)
}

/// Bookmarks as (level, title, page).
pub(crate) fn outline(pdf: &Pdf) -> Vec<(usize, String, u32)> {
    let mut out = vec![];
    // Damage here only costs the chapter names, so keep whatever was read.
    let _ = catch_unwind(AssertUnwindSafe(|| read_outline(pdf, &mut out)));
    out
}

fn read_outline(pdf: &Pdf, out: &mut Vec<(usize, String, u32)>) -> Option<()> {
    let pages: HashMap<ObjectIdentifier, u32> =
        pdf.pages().iter().enumerate().filter_map(|(i, p)| Some((p.raw().obj_id()?, i as u32 + 1))).collect();
    let root: Dict<'_> = pdf.xref().get(pdf.xref().root_id())?;
    let first: Dict<'_> = root.get::<Dict<'_>>("Outlines")?.get("First")?;
    let mut names: HashMap<Vec<u8>, Object<'_>> = HashMap::new();
    if let Some(old) = root.get::<Dict<'_>>("Dests") {
        for key in old.keys() {
            if let Some(value) = old.get::<Object<'_>>(&key) {
                names.insert(key.as_ref().to_vec(), value);
            }
        }
    }
    let tree = root.get::<Dict<'_>>("Names").and_then(|n| n.get::<Dict<'_>>("Dests"));
    let mut nodes: Vec<Dict<'_>> = tree.into_iter().collect();
    for _ in 0..20_000 {
        let Some(node) = nodes.pop() else { break };
        if let Some(pairs) = node.get::<Array<'_>>("Names") {
            let mut pairs = pairs.iter::<Object<'_>>();
            while let (Some(key), Some(value)) = (pairs.next(), pairs.next()) {
                if let Some(key) = key.into_string() {
                    names.insert(key.as_bytes().to_vec(), value);
                }
            }
        }
        if let Some(kids) = node.get::<Array<'_>>("Kids") {
            nodes.extend(kids.iter::<Object<'_>>().filter_map(Object::into_dict));
        }
    }
    let target = |entry: &Dict<'_>| -> Option<u32> {
        let mut dest = entry
            .get::<Object<'_>>("Dest")
            .or_else(|| entry.get::<Dict<'_>>("A").and_then(|a| a.get::<Object<'_>>("D")))?;
        for _ in 0..4 {
            dest = match dest {
                Object::Array(array) => {
                    return match array.raw_iter().next()? {
                        MaybeRef::Ref(r) => pages.get(&r.into()).copied(),
                        MaybeRef::NotRef(o) => u32::try_from(o.into_i32()?).ok().map(|n| n + 1),
                    };
                }
                Object::Dict(dict) => dict.get("D")?,
                Object::String(s) => names.get(s.as_bytes())?.clone(),
                Object::Name(n) => names.get(n.as_ref() as &[u8])?.clone(),
                _ => return None,
            };
        }
        None
    };
    let mut stack = vec![(1usize, first)];
    for _ in 0..20_000 {
        let Some((level, entry)) = stack.pop() else { break };
        if let Some(title) = entry.get::<PdfString<'_>>("Title").and_then(|t| text(t.as_bytes()))
            && let Some(page) = target(&entry)
        {
            out.push((level, title, page));
        }
        if let Some(next) = entry.get::<Dict<'_>>("Next") {
            stack.push((level, next));
        }
        if level < 8
            && let Some(child) = entry.get::<Dict<'_>>("First")
        {
            stack.push((level + 1, child));
        }
    }
    Some(())
}

/// An encryption entry in the file's trailer.
pub(crate) enum Encryption {
    Inline,
    /// Kept in this object.
    Object(u32, i32),
}

/// Finds entries such as `/Encrypt 12 0 R` or `/Encrypt <<`.
pub(crate) fn encryption_entries(bytes: &[u8]) -> Vec<Encryption> {
    let key = b"/Encrypt";
    let mut out = vec![];
    let mut from = 0;
    while let Some(at) = bytes[from..].windows(key.len()).position(|w| w == key) {
        from += at + key.len();
        let rest = bytes[from..].trim_ascii_start();
        if rest.starts_with(b"<<") {
            out.push(Encryption::Inline);
            continue;
        }
        let mut parts = rest[..rest.len().min(24)].split(u8::is_ascii_whitespace).filter(|p| !p.is_empty());
        let mut number = || std::str::from_utf8(parts.next()?).ok()?.parse::<u32>().ok();
        if let (Some(id), Some(generation)) = (number(), number())
            && parts.next().is_some_and(|p| p.starts_with(b"R"))
        {
            out.push(Encryption::Object(id, generation as i32));
        }
    }
    out
}

/// Whether the file is protected. Some tools remove protection but leave a reference to a record
/// that is gone; such a file is not encrypted.
pub(crate) fn is_encrypted(pdf: &Pdf, entries: &[Encryption]) -> bool {
    entries.iter().any(|entry| match entry {
        Encryption::Inline => true,
        Encryption::Object(id, generation) => pdf
            .xref()
            .get::<Dict<'_>>(ObjectIdentifier::new(*id, *generation))
            .is_some_and(|d| d.contains_key("Filter")),
    })
}
