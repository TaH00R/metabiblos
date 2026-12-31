//! Font names and the symbol fonts whose character codes do not follow any text encoding.

use std::{
    collections::{HashMap, HashSet},
    panic::{AssertUnwindSafe, catch_unwind},
};

use hayro_font::{FontCache, FontGlyph};
use hayro_interpret::InterpreterSettings;
use hayro_syntax::{
    object::{Dict, Name, ObjectIdentifier, Stream},
    page::{Page, Resources},
};

#[derive(Debug, Clone, Default)]
pub(crate) struct Font {
    pub bold: bool,
    pub italic: bool,
    /// Holds mathematical symbols or variables rather than running text.
    pub math: bool,
    /// Every character has the same width.
    pub mono: bool,
    table: Option<&'static [(u32, &'static str)]>,
}

impl Font {
    pub fn named(name: &str) -> Self {
        // Subset fonts are named "ABCDEF+Name".
        let name = name.split_once('+').map_or(name, |(tag, rest)| if tag.len() == 6 { rest } else { name });
        let lower = name.to_ascii_lowercase();
        let has = |words: &[&str]| words.iter().any(|w| lower.contains(w));
        let table = MATHTIME.iter().find(|(prefix, _)| name.starts_with(prefix)).map(|(_, t)| *t);
        Self {
            bold: has(&["bold", "black", "heavy", "demi", "cmbx", "-bd"]),
            italic: has(&["ital", "obli", "-obl", "cmti", "cmmi", "slant"])
                || name.ends_with("It")
                || ["MT2MI", "MT2BMI", "MTMI"].iter().any(|p| name.starts_with(p)),
            math: table.is_some()
                || has(&["cmsy", "cmmi", "cmex", "msam", "msbm", "math", "eufm", "rsfs", "symbol", "stix"])
                || has(&["euex", "eurm", "eusm", "wasy", "lasy", "mtmi", "mtsy", "mtex"]),
            mono: has(&[
                "mono",
                "courier",
                "consol",
                "menlo",
                "typewriter",
                "cmtt",
                "lettergothic",
                "monaco",
            ]) || has(&["sourcecode", "firacode", "inconsolata", "lucidasanst", "nimbusmon", "-tt"]),
            table,
        }
    }

    /// What this code stands for, where the file itself is known to say something wrong.
    pub fn symbol(&self, code: u32) -> Option<&'static str> {
        self.table?.iter().find(|(c, _)| *c == code).map(|(_, s)| *s)
    }
}

/// Fonts by the identity of their outlines, collected as pages are read.
#[derive(Default)]
pub(crate) struct Fonts {
    known: HashMap<u128, Font>,
    seen: HashSet<ObjectIdentifier>,
}

impl Fonts {
    pub fn get(&self, key: u128) -> Option<&Font> {
        self.known.get(&key)
    }

    pub fn learn(&mut self, page: &Page<'_>) {
        // A damaged font costs its name, not the page.
        let _ = catch_unwind(AssertUnwindSafe(|| self.visit(page.resources(), 0)));
    }

    fn visit<'a>(&mut self, resources: &Resources<'a>, depth: u8) {
        let settings = InterpreterSettings::default();
        let cache = FontCache::new();
        for key in resources.fonts.keys() {
            let Some(dict) = resources.fonts.get::<Dict<'a>>(&key) else { continue };
            if dict.obj_id().is_some_and(|id| !self.seen.insert(id)) {
                continue;
            }
            let Some(name) = dict.get::<Name<'_>>("BaseFont") else { continue };
            let name = String::from_utf8_lossy(name.as_ref()).into_owned();
            let Some(font) = cache.font(&dict, &settings.font_resolver, &settings.cmap_resolver) else {
                continue;
            };
            let code = font.read_code(b"AA", 0);
            if let FontGlyph::Outline(glyph) = font.glyph(font.map_code(code), code) {
                self.known.insert(glyph.identifier().font_key(), Font::named(&name));
            }
        }
        if depth >= 3 {
            return;
        }
        for key in resources.x_objects.keys() {
            let Some(form) = resources.x_objects.get::<Stream<'a>>(&key) else { continue };
            let dict = form.dict();
            if dict.obj_id().is_some_and(|id| !self.seen.insert(id)) {
                continue;
            }
            if let Some(inner) = dict.get::<Dict<'a>>("Resources") {
                self.visit(&Resources::new(inner), depth + 1);
            }
        }
    }
}

type Table = &'static [(u32, &'static str)];

/// The MathTime family names its glyphs after the letters of an ordinary encoding, so PDFs made
/// with it claim that "=" is "D". Read off the outlines in Cormen et al., "Introduction to
/// Algorithms"; codes that were not seen are left alone.
const MATHTIME: [(&str, Table); 9] = [
    ("MT2MI", ITALIC),
    ("MT2BMI", ITALIC),
    ("MT2MS", ITALIC),
    ("MT2SY", SIGNS),
    ("MT2BSY", SIGNS),
    ("MT2EX", LARGE),
    ("MT2HRB", DOUBLE),
    ("MTMI", ITALIC),
    ("MTSY", SIGNS),
];

const ITALIC: Table = &[
    (0x0a, "Ω"),
    (0x0b, "α"),
    (0x0c, "β"),
    (0x0d, "γ"),
    (0x0e, "δ"),
    (0x0f, "ϵ"),
    (0x10, "ζ"),
    (0x11, "η"),
    (0x15, "λ"),
    (0x16, "μ"),
    (0x17, "ν"),
    (0x19, "π"),
    (0x1a, "ρ"),
    (0x1b, "σ"),
    (0x1e, "ϕ"),
    (0x21, "ω"),
    (0x22, "ε"),
    (0x2e, "("),
    (0x2f, ")"),
    (0x3a, "."),
    (0x3b, ","),
    (0x3c, "<"),
    (0x3d, "/"),
    (0x3e, ">"),
    (0x3f, "⋆"),
    (0x7f, "Ω"),
    (0x81, "Δ"),
    (0x82, "Θ"),
    (0x85, "Π"),
    (0x86, "Σ"),
    (0x88, "Φ"),
    (0x8a, "!"),
    (0x8c, "["),
    (0x8d, "]"),
    (0xb4, "z"),
];

const SIGNS: Table = &[
    (0x00, "−"),
    (0x01, "·"),
    (0x02, "×"),
    (0x03, "∗"),
    (0x06, "±"),
    (0x08, "⊕"),
    (0x0a, "⊗"),
    (0x0d, "○"),
    (0x0f, "•"),
    (0x11, "≡"),
    (0x12, "⊆"),
    (0x14, "≤"),
    (0x15, "≥"),
    (0x19, "≈"),
    (0x1c, "≪"),
    (0x1d, "≫"),
    (0x20, "←"),
    (0x21, "→"),
    (0x22, "↑"),
    (0x23, "↓"),
    (0x24, "↔"),
    (0x28, "⇐"),
    (0x29, "⇒"),
    (0x2d, "↖"),
    (0x30, "′"),
    (0x31, "∞"),
    (0x32, "∈"),
    (0x36, "/"),
    (0x3a, "¬"),
    (0x3b, "∅"),
    (0x43, "+"),
    (0x44, "="),
    (0x49, ";"),
    (0x4e, "¯"),
    (0x57, ":"),
    (0x5b, "∪"),
    (0x5c, "∩"),
    (0x5e, "∧"),
    (0x5f, "∨"),
    (0x62, "⌊"),
    (0x63, "⌋"),
    (0x64, "⌈"),
    (0x65, "⌉"),
    (0x66, "{"),
    (0x67, "}"),
    (0x68, "⟨"),
    (0x69, "⟩"),
    (0x6a, "|"),
    (0x6b, "‖"),
    (0x70, "√"),
    (0x79, "ˆ"),
    (0x85, "∉"),
    (0x86, "∠"),
    (0x8f, "⟸"),
    (0xa4, "≠"),
];

/// Large delimiters and operators. Pieces of a tall brace carry no meaning on their own.
const LARGE: Table = &[
    (0x00, "("),
    (0x01, ")"),
    (0x02, "["),
    (0x03, "]"),
    (0x04, "⌊"),
    (0x05, "⌋"),
    (0x06, "⌈"),
    (0x07, "⌉"),
    (0x08, "{"),
    (0x09, "}"),
    (0x10, "("),
    (0x11, ")"),
    (0x12, "("),
    (0x13, ")"),
    (0x16, "⌊"),
    (0x17, "⌋"),
    (0x18, "⌈"),
    (0x19, "⌉"),
    (0x1a, "{"),
    (0x1b, "}"),
    (0x20, "("),
    (0x21, ")"),
    (0x22, "["),
    (0x23, "]"),
    (0x28, "{"),
    (0x29, "}"),
    (0x38, "{"),
    (0x4d, "⨁"),
    (0x50, "∑"),
    (0x51, "∏"),
    (0x58, "∑"),
    (0x59, "∏"),
    (0x5a, "∫"),
    (0x5b, "⋃"),
    (0x6a, "⌊"),
    (0x6b, "⌋"),
    (0x6c, "⌈"),
    (0x6d, "⌉"),
    (0x70, "√"),
];

const DOUBLE: Table = &[(0x43, "ℂ"), (0x4e, "ℕ"), (0x52, "ℝ"), (0x5a, "ℤ")];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fonts_are_told_apart_by_name() {
        let f = Font::named("EBHEIH+MT2SYT");
        assert!(f.math && f.symbol(0x44) == Some("=") && f.symbol(0x99).is_none());
        let f = Font::named("ABCDEF+MinionPro-SemiboldIt");
        assert!(f.bold && f.italic && !f.math);
        let f = Font::named("TimesNewRoman");
        assert!(!f.bold && !f.italic && !f.math && f.symbol(0x44).is_none());
    }
}
