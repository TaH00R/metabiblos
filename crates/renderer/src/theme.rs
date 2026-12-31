use serde::{Deserialize, Serialize};

use crate::RenderError;

/// A complete, self-contained set of design tokens. Values are typed and range-checked, so a theme
/// can never carry CSS of its own.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Theme {
    pub schema_version: u32,
    pub id: String,
    pub name: String,
    pub colors: Colors,
    pub font_body: Font,
    pub font_heading: Font,
    pub font_code: Font,
    /// CSS pixels.
    pub font_size: f64,
    pub line_height: f64,
    /// `ch` units.
    pub content_width: f64,
    pub paragraphs: Paragraphs,
    pub headings: Headings,
    pub navigation: Navigation,
    // Added later; themes saved before that get the behavior they had.
    #[serde(default)]
    pub align: Align,
    #[serde(default)]
    pub hyphenate: bool,
    #[serde(default)]
    pub drop_caps: bool,
    /// Multiplies every heading size.
    #[serde(default = "one")]
    pub heading_scale: f64,
    /// Extra space between letters, in em.
    #[serde(default)]
    pub letter_spacing: f64,
    #[serde(default)]
    pub figures: Figures,
    /// Largest picture width, in percent of the text width.
    #[serde(default = "hundred")]
    pub figure_width: f64,
    /// Recolors formulas and pictures to suit a dark page. Formulas always adapt.
    #[serde(default)]
    pub adapt_pictures: bool,
    #[serde(default)]
    pub links: Links,
    #[serde(default)]
    pub title_page: TitlePage,
    #[serde(default)]
    pub reading: Reading,
    #[serde(default)]
    pub contents: Contents,
}

fn one() -> f64 {
    1.0
}

fn hundred() -> f64 {
    100.0
}

macro_rules! choice {
    ($(#[$doc:meta])* $name:ident { $first:ident $(, $rest:ident)* }) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "lowercase")]
        pub enum $name {
            #[default]
            $first,
            $($rest),*
        }
    };
}

choice!(Align { Start, Justify });
choice!(Figures { Plain, Framed, Card });
choice!(Links { Underlined, Plain });
choice!(TitlePage { Plain, Centered, Band });
choice!(
    /// Whether a page holding the whole book scrolls through or shows one chapter at a time.
    Reading { Scroll, Chapters }
);
choice!(
    /// How deep the contents go.
    Contents { Sections, Chapters }
);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Colors {
    pub background: String,
    pub surface: String,
    pub text: String,
    pub muted: String,
    pub accent: String,
    pub border: String,
    pub code_background: String,
    pub code_text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Font {
    Serif,
    Humanist,
    Slab,
    Sans,
    Mono,
    Classic,
    Rounded,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Paragraphs {
    Spaced,
    Indented,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Headings {
    Plain,
    Centered,
    Ruled,
    Prompt,
    Caps,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Navigation {
    /// Contents stay visible beside the text on wide screens.
    Sidebar,
    /// Contents open on demand at every size.
    Drawer,
}

impl Font {
    /// System stacks only: nothing to license, nothing to download.
    fn stack(self) -> &'static str {
        match self {
            Self::Serif => {
                "\"Iowan Old Style\",\"Palatino Linotype\",Palatino,\"Book Antiqua\",Georgia,serif"
            }
            Self::Humanist => "Optima,Candara,\"Noto Sans\",\"Gill Sans\",sans-serif",
            Self::Slab => "Rockwell,\"Roboto Slab\",\"DejaVu Serif\",\"Sitka Small\",serif",
            Self::Sans => "system-ui,\"Segoe UI\",Roboto,\"Helvetica Neue\",Arial,sans-serif",
            Self::Classic => {
                "\"Latin Modern Roman\",\"STIX Two Text\",\"Times New Roman\",\"Liberation Serif\",Times,serif"
            }
            Self::Rounded => "ui-rounded,\"SF Pro Rounded\",Nunito,Quicksand,Ubuntu,\"Segoe UI\",sans-serif",
            Self::Mono => "ui-monospace,\"Cascadia Code\",Menlo,Consolas,\"DejaVu Sans Mono\",monospace",
        }
    }
}

struct Preset(&'static str, [&'static str; 8], [Font; 2], [f64; 3], Paragraphs, Headings, Navigation);

// Colors: background, surface, text, muted, accent, border, code background, code text.
const PRESETS: [Preset; 10] = [
    Preset(
        "Paper",
        ["#fbf8f1", "#f3eee2", "#23201b", "#655d50", "#9a3b1b", "#ddd4c2", "#f0eadc", "#3a342a"],
        [Font::Serif, Font::Serif],
        [18.0, 1.65, 68.0],
        Paragraphs::Indented,
        Headings::Centered,
        Navigation::Sidebar,
    ),
    Preset(
        "Midnight",
        ["#10141f", "#181e2d", "#dfe4ef", "#9aa5bd", "#8ab4ff", "#2b3448", "#0b0e17", "#cdd7ee"],
        [Font::Sans, Font::Sans],
        [17.0, 1.7, 70.0],
        Paragraphs::Spaced,
        Headings::Plain,
        Navigation::Sidebar,
    ),
    Preset(
        "Academic",
        ["#ffffff", "#f4f6f9", "#1a1d23", "#555d6b", "#1c4e8c", "#cfd6e0", "#f4f6f9", "#22314a"],
        [Font::Serif, Font::Sans],
        [17.0, 1.55, 76.0],
        Paragraphs::Spaced,
        Headings::Ruled,
        Navigation::Sidebar,
    ),
    Preset(
        "Terminal",
        ["#0c110d", "#121a14", "#b9e6bf", "#7fae87", "#ffc66b", "#26382a", "#070b08", "#d6f5da"],
        [Font::Mono, Font::Mono],
        [16.0, 1.6, 80.0],
        Paragraphs::Spaced,
        Headings::Prompt,
        Navigation::Drawer,
    ),
    Preset(
        "Sepia",
        ["#f1e3c8", "#e8d7b6", "#43321f", "#6b5539", "#7a3e12", "#cdb88f", "#e8d7b6", "#4a3723"],
        [Font::Slab, Font::Slab],
        [18.0, 1.75, 62.0],
        Paragraphs::Indented,
        Headings::Caps,
        Navigation::Drawer,
    ),
    Preset(
        "Minimal",
        ["#ffffff", "#fafafa", "#111111", "#666666", "#111111", "#e6e6e6", "#f5f5f5", "#222222"],
        [Font::Humanist, Font::Humanist],
        [18.0, 1.8, 60.0],
        Paragraphs::Spaced,
        Headings::Plain,
        Navigation::Drawer,
    ),
    Preset(
        "Textbook",
        ["#fffffb", "#f1f5f4", "#1c2422", "#51605c", "#0b6b5d", "#cbd8d4", "#eef4f2", "#1f3a35"],
        [Font::Classic, Font::Sans],
        [18.0, 1.55, 72.0],
        Paragraphs::Indented,
        Headings::Ruled,
        Navigation::Sidebar,
    ),
    Preset(
        "Slate",
        ["#22272e", "#2b313a", "#dde3ea", "#a3b0bf", "#f0b67f", "#404954", "#1b1f25", "#d3dbe4"],
        [Font::Humanist, Font::Humanist],
        [17.0, 1.7, 70.0],
        Paragraphs::Spaced,
        Headings::Plain,
        Navigation::Sidebar,
    ),
    Preset(
        "Rose",
        ["#fdf6f5", "#f7e9e8", "#33242a", "#74565f", "#a8324f", "#e8cfd0", "#f7e9e8", "#4b2a35"],
        [Font::Serif, Font::Rounded],
        [18.0, 1.7, 66.0],
        Paragraphs::Spaced,
        Headings::Centered,
        Navigation::Sidebar,
    ),
    Preset(
        "Contrast",
        ["#000000", "#141414", "#ffffff", "#d6d6d6", "#ffd60a", "#8c8c8c", "#141414", "#ffffff"],
        [Font::Sans, Font::Sans],
        [20.0, 1.7, 66.0],
        Paragraphs::Spaced,
        Headings::Plain,
        Navigation::Drawer,
    ),
];

pub fn themes() -> Vec<Theme> {
    PRESETS
        .iter()
        .map(|p| {
            let textbook = p.0 == "Textbook";
            let c = p.1.map(str::to_owned);
            let [background, surface, text, muted, accent, border, code_background, code_text] = c;
            Theme {
                schema_version: 1,
                id: p.0.to_lowercase(),
                name: p.0.into(),
                colors: Colors {
                    background,
                    surface,
                    text,
                    muted,
                    accent,
                    border,
                    code_background,
                    code_text,
                },
                font_body: p.2[0],
                font_heading: p.2[1],
                font_code: Font::Mono,
                font_size: p.3[0],
                line_height: p.3[1],
                content_width: p.3[2],
                paragraphs: p.4,
                headings: p.5,
                navigation: p.6,
                align: if textbook { Align::Justify } else { Align::Start },
                hyphenate: textbook,
                drop_caps: p.0 == "Rose",
                heading_scale: 1.0,
                letter_spacing: 0.0,
                figures: if p.0 == "Slate" { Figures::Card } else { Figures::Plain },
                figure_width: 100.0,
                adapt_pictures: false,
                links: Links::Underlined,
                title_page: match p.0 {
                    "Textbook" => TitlePage::Band,
                    "Rose" => TitlePage::Centered,
                    _ => TitlePage::Plain,
                },
                reading: Reading::Scroll,
                contents: Contents::Sections,
            }
        })
        .collect()
}

pub fn theme(id: &str) -> Option<Theme> {
    themes().into_iter().find(|t| t.id == id)
}

fn luminance(hex: &str) -> f64 {
    let channel = |i: usize| {
        let v = f64::from(u8::from_str_radix(&hex[i..i + 2], 16).unwrap_or(0)) / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * channel(1) + 0.7152 * channel(3) + 0.0722 * channel(5)
}

/// WCAG contrast ratio of two `#rrggbb` colors.
pub fn contrast(a: &str, b: &str) -> f64 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

impl Theme {
    /// Rejects malformed tokens and any text color below WCAG AA (4.5:1).
    pub fn validate(&self) -> Result<(), RenderError> {
        let fail = |m: String| Err(RenderError::Theme(m));
        if self.schema_version != 1 {
            return fail(format!("unsupported theme version {}", self.schema_version));
        }
        if !metabiblos_model::is_valid_id(&self.id) || self.name.is_empty() || self.name.chars().count() > 80
        {
            return fail("invalid theme id or name".into());
        }
        let c = &self.colors;
        for color in [
            &c.background,
            &c.surface,
            &c.text,
            &c.muted,
            &c.accent,
            &c.border,
            &c.code_background,
            &c.code_text,
        ] {
            let hex = color.len() == 7
                && color.starts_with('#')
                && color.bytes().skip(1).all(|b| b.is_ascii_hexdigit());
            if !hex {
                return fail(format!("{color:?} is not a #rrggbb color"));
            }
        }
        for (name, value, low, high) in [
            ("font size", self.font_size, 12.0, 32.0),
            ("line height", self.line_height, 1.2, 2.4),
            ("content width", self.content_width, 30.0, 120.0),
            ("heading scale", self.heading_scale, 0.7, 1.6),
            ("letter spacing", self.letter_spacing, -0.03, 0.15),
            ("picture width", self.figure_width, 30.0, 100.0),
        ] {
            if !(low..=high).contains(&value) {
                return fail(format!("{name} must be between {low} and {high}"));
            }
        }
        for (name, fore, back) in [
            ("text on background", &c.text, &c.background),
            ("text on surface", &c.text, &c.surface),
            ("muted text on background", &c.muted, &c.background),
            ("muted text on surface", &c.muted, &c.surface),
            ("accent on background", &c.accent, &c.background),
            ("accent on surface", &c.accent, &c.surface),
            ("code text on code background", &c.code_text, &c.code_background),
        ] {
            let ratio = contrast(fore, back);
            if ratio < 4.5 {
                return fail(format!(
                    "{name} has contrast {ratio:.1}:1; at least 4.5:1 is needed to be readable"
                ));
            }
        }
        Ok(())
    }

    pub(crate) fn css_variables(&self) -> String {
        let c = &self.colors;
        format!(
            ":root{{--bg:{};--surface:{};--text:{};--muted:{};--accent:{};--border:{};--code-bg:{};--code-text:{};\
             --body:{};--heading:{};--code:{};--size:{}px;--leading:{};--measure:{}ch;--hscale:{};--tracking:{}em;--figure:{}%}}\n",
            c.background,
            c.surface,
            c.text,
            c.muted,
            c.accent,
            c.border,
            c.code_background,
            c.code_text,
            self.font_body.stack(),
            self.font_heading.stack(),
            self.font_code.stack(),
            self.font_size,
            self.line_height,
            self.content_width,
            self.heading_scale,
            self.letter_spacing,
            self.figure_width,
        )
    }

    pub(crate) fn body_class(&self) -> String {
        let paragraphs = match self.paragraphs {
            Paragraphs::Spaced => "p-spaced",
            Paragraphs::Indented => "p-indented",
        };
        let headings = match self.headings {
            Headings::Plain => "h-plain",
            Headings::Centered => "h-centered",
            Headings::Ruled => "h-ruled",
            Headings::Prompt => "h-prompt",
            Headings::Caps => "h-caps",
        };
        let nav = match self.navigation {
            Navigation::Sidebar => "nav-sidebar",
            Navigation::Drawer => "nav-drawer",
        };
        let mut out = format!("{paragraphs} {headings} {nav}");
        let options = [
            (self.align == Align::Justify, "justify"),
            (self.hyphenate, "hyphenate"),
            (self.drop_caps, "drop-caps"),
            (self.figures == Figures::Framed, "fig-framed"),
            (self.figures == Figures::Card, "fig-card"),
            (self.links == Links::Plain, "links-plain"),
            (self.title_page == TitlePage::Centered, "title-centered"),
            (self.title_page == TitlePage::Band, "title-band"),
            (self.reading == Reading::Chapters, "by-chapter"),
            (self.contents == Contents::Chapters, "toc-chapters"),
            (luminance(&self.colors.background) < 0.2, "dark"),
            (self.adapt_pictures, "adapt"),
        ];
        for (_, class) in options.iter().filter(|o| o.0) {
            out.push(' ');
            out.push_str(class);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_are_valid_and_distinct() {
        let all = themes();
        assert_eq!(all.len(), 10);
        for (i, t) in all.iter().enumerate() {
            t.validate().unwrap();
            assert!(
                all[i + 1..]
                    .iter()
                    .all(|o| o.id != t.id && (&o.colors, o.headings) != (&t.colors, t.headings))
            );
        }
    }

    #[test]
    fn unsafe_or_unreadable_tokens_are_rejected() {
        let ok = theme("paper").unwrap();
        for color in ["red", "#fff", "#12345g", "#111;}", "#ééé"] {
            let mut t = ok.clone();
            t.colors.border = color.into();
            assert!(t.validate().is_err(), "{color}");
        }
        let mut t = ok.clone();
        t.colors.text = "#eeeeee".into();
        assert!(t.validate().unwrap_err().to_string().contains("contrast"));
        let mut t = ok;
        t.font_size = f64::NAN;
        assert!(t.validate().is_err());
    }
}
