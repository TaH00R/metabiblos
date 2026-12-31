//! Finds the parts of a page that are more than running text: pictures, drawings, formulas, tables,
//! algorithms and notes. Each region leaves the text flow and is replaced by one placeholder line.

use std::collections::{HashMap, HashSet};

use crate::{
    pdf::{Metrics, columns, half, rows, starts_with_bullet},
    pdf_math,
    pdf_text::*,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Figure,
    Equation,
    Table,
    /// A page with nothing readable on it, kept as a picture.
    WholePage,
}

/// Cells of a rebuilt table, each a list of text pieces.
pub(crate) struct Grid {
    pub rows: Vec<Vec<Vec<Line>>>,
    pub headers: usize,
}

pub(crate) struct Region {
    pub page: u32,
    pub kind: Kind,
    /// Left, top, right, bottom in points.
    pub area: [f64; 4],
    pub caption: Vec<Line>,
    /// Words found inside.
    pub text: String,
    pub grid: Option<Grid>,
}

type Area = [f64; 4];

fn union(a: Area, b: Area) -> Area {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
}

fn width(a: &Area) -> f64 {
    a[2] - a[0]
}

fn height(a: &Area) -> f64 {
    a[3] - a[1]
}

fn near(a: &Area, b: &Area, gap: f64) -> bool {
    a[0] - gap <= b[2] && b[0] - gap <= a[2] && a[1] - gap <= b[3] && b[1] - gap <= a[3]
}

fn area_of(line: &Line) -> Area {
    [line.x0, line.top, line.x1, line.bottom]
}

fn holds(area: &Area, line: &Line, slack: f64) -> bool {
    let (x, y) = ((line.x0 + line.x1) / 2.0, line.y - line.size * 0.3);
    x >= area[0] - slack && x <= area[2] + slack && y >= area[1] - slack && y <= area[3] + slack
}

fn words(line: &Line) -> usize {
    line.text.split_whitespace().filter(|w| w.chars().filter(|c| c.is_alphabetic()).count() >= 3).count()
}

const FUNCTIONS: [&str; 24] = [
    "log",
    "sin",
    "cos",
    "tan",
    "max",
    "min",
    "lim",
    "mod",
    "exp",
    "sup",
    "inf",
    "deg",
    "det",
    "gcd",
    "arg",
    "sign",
    "var",
    "otherwise",
    "softmax",
    "argmax",
    "argmin",
    "cot",
    "sec",
    "dim",
];

/// Letters that belong to sentences, against all visible characters.
fn prose(line: &Line) -> (usize, usize) {
    let visible = line.text.chars().filter(|c| !c.is_whitespace()).count();
    let mut math = HashSet::new();
    for g in &line.glyphs {
        if g.style.math || g.style.script != 0 {
            math.insert(g.start);
        }
    }
    let mut at = 0;
    let mut letters = 0;
    for word in line.text.split_inclusive(char::is_whitespace) {
        let plain: String = word.chars().filter(|c| c.is_alphabetic()).collect();
        let ordinary = !(at..at + word.len()).any(|i| math.contains(&i));
        if ordinary && plain.chars().count() >= 3 && !FUNCTIONS.contains(&plain.as_str()) {
            letters += plain.chars().count();
        }
        at += word.len();
    }
    (letters, visible)
}

fn signs(line: &Line) -> usize {
    line.text
        .chars()
        .filter(|c| matches!(c, '=' | '<' | '>' | '+' | '±' | '×' | '√' | '\u{2200}'..='\u{22ff}' | '\u{e000}'..='\u{f8ff}'))
        .count()
}

/// Reads "Figure 3.1", "Fig. 2" or "Table A-4" at the start. Returns the kind, the number and
/// where the rest begins.
pub(crate) fn label(text: &str) -> Option<(&'static str, String, usize)> {
    const NAMES: [(&str, &str); 14] = [
        ("Figure", "figure"),
        ("FIGURE", "figure"),
        ("Fig.", "figure"),
        ("FIG.", "figure"),
        ("Fig", "figure"),
        ("Table", "table"),
        ("TABLE", "table"),
        ("Equation", "equation"),
        ("Listing", "listing"),
        ("Example", "listing"),
        ("Algorithm", "listing"),
        ("Chart", "figure"),
        ("Plate", "figure"),
        ("Diagram", "figure"),
    ];
    let start = text.len() - text.trim_start().len();
    let trimmed = &text[start..];
    let (word, kind) = NAMES.iter().find(|(w, _)| trimmed.starts_with(w))?;
    let rest = &trimmed[word.len()..];
    let spaces = rest.len() - rest.trim_start().len();
    if spaces == 0 {
        return None;
    }
    let number: String =
        rest[spaces..].chars().take_while(|c| c.is_ascii_alphanumeric() || ".-–".contains(*c)).collect();
    let number = number.trim_end_matches(['.', '-', '–']);
    let plain = number.split(['.', '-', '–']).enumerate().all(|(i, part)| {
        let digits = part.trim_end_matches(|c: char| c.is_ascii_lowercase());
        let letter = i == 0 && part.len() == 1 && part.chars().all(|c| c.is_ascii_uppercase());
        let roman = i == 0 && part.chars().all(|c| "IVX".contains(c));
        letter || roman || (!digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()))
    });
    let end = start + word.len() + spaces + number.len();
    (plain && !number.is_empty()).then(|| (*kind, number.replace('–', "-"), end))
}

/// Shapes that touch or nearly touch, taken together.
struct Cluster {
    area: Area,
    images: usize,
    /// Shapes with slanted or curved edges.
    free: usize,
    square: usize,
    rules: usize,
}

struct PageScan<'a> {
    page: &'a Page,
    lines: &'a [Line],
    metrics: &'a Metrics,
    size: f64,
    /// Lines of running text.
    body: Vec<bool>,
    taken: Vec<bool>,
}

impl PageScan<'_> {
    fn free(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.lines.len()).filter(|i| !self.taken[*i])
    }

    /// Stops a region from growing: running text, headings and lists.
    fn barrier(&self, i: usize) -> bool {
        let line = &self.lines[i];
        // Dots alone are an ellipsis in a drawing, not a list.
        let item =
            starts_with_bullet(&line.text) && line.text.chars().filter(|c| c.is_alphanumeric()).count() >= 3;
        // Bold cells in a row of a table look like headings, but headings stand alone.
        let cell = || {
            self.lines.iter().any(|l| {
                (l.y - line.y).abs() < line.size * 0.3
                    && (l.x0 - line.x1).max(line.x0 - l.x1) > line.size * 2.5
            })
        };
        self.body[i] || item || (self.metrics.level(line).is_some() && !cell())
    }

    /// A caption and all its lines, if one starts here.
    fn caption(&self, i: usize) -> Option<(&'static str, Vec<usize>)> {
        let first = &self.lines[i];
        let (kind, _, end) = label(&first.text)?;
        let rest = &first.text[end..];
        let style = first.glyphs.iter().find(|g| g.start >= first.text.len() - first.text.trim_start().len());
        let styled = style.is_some_and(|g| g.style.bold || g.style.italic);
        let smaller = half(first.size) + 1 < self.metrics.body;
        let titled = rest.starts_with(['.', ':', '–', '—'])
            && rest[1..]
                .trim_start_matches(|c: char| !c.is_alphanumeric())
                .starts_with(|c: char| !c.is_lowercase());
        let alone = rest.trim().is_empty()
            && !self.lines.iter().any(|l| {
                (l.y - first.y).abs() < first.size * 0.3
                    && l.x0 > first.x1
                    && l.x0 - first.x1 < first.size * 0.6
            });
        // "Figure 3.1 shows ..." is a sentence, not a caption.
        if !(styled || smaller || titled || alone) || rest.starts_with(')') {
            return None;
        }
        let mut members = vec![i];
        let mut area = area_of(first);
        let mut last = first.y;
        let same_size = (half(first.size) - self.metrics.body).abs() <= 1;
        let step = if same_size { self.metrics.leading * 1.15 } else { first.size * 1.5 };
        let mut order: Vec<usize> =
            self.free().filter(|j| *j != i && self.lines[*j].y >= first.y - 1.0).collect();
        order.sort_by(|a, b| self.lines[*a].y.total_cmp(&self.lines[*b].y));
        for j in order {
            let line = &self.lines[j];
            if line.y - last > step {
                break;
            }
            let beside = (line.y - first.y).abs() < first.size * 0.3
                && line.x0 >= first.x1 - 1.0
                && line.x0 - area[2] < first.size * 4.0;
            let under = line.x0 < area[2] && line.x1 > area[0] && line.y > first.y + first.size * 0.5;
            let alike = (half(line.size) - half(first.size)).abs() <= 1 || line.size < first.size;
            let italic = |l: &Line| l.glyphs.iter().filter(|g| g.style.italic).count() * 2 > l.glyphs.len();
            let continues = !same_size || italic(line) == italic(first);
            if (beside || (under && continues)) && alike && label(&line.text).is_none() && !line.code {
                members.push(j);
                area = union(area, area_of(line));
                last = last.max(line.y);
            }
        }
        members.sort_by(|a, b| {
            let (a, b) = (&self.lines[*a], &self.lines[*b]);
            if (a.y - b.y).abs() < a.size.max(b.size) * 0.4 {
                a.x0.total_cmp(&b.x0)
            } else {
                a.y.total_cmp(&b.y)
            }
        });
        Some((kind, members))
    }
}

/// Joins marks into clusters. Also returns free-standing horizontal rules.
fn clusters(scan: &PageScan<'_>) -> (Vec<Cluster>, Vec<Area>) {
    let (w, h) = (scan.page.width, scan.page.height);
    let on_text = |m: &Mark| {
        // Highlighting, underlines and boxes behind words in a sentence.
        height(&m.area) <= scan.metrics.leading * 1.8
            && !m.image
            && scan.lines.iter().zip(&scan.body).any(|(l, body)| {
                *body
                    && l.y > m.area[1] - 1.0
                    && l.y - l.size * 0.7 < m.area[3] + 1.0
                    && m.area[0] >= l.x0 - 4.0
                    && m.area[2] <= l.x1 + 4.0
            })
    };
    let mut rules: Vec<Area> = vec![];
    let mut out: Vec<Cluster> = vec![];
    let join = |out: &mut Vec<Cluster>, mut new: Cluster, gap: f64| {
        while let Some(i) = out.iter().position(|c| near(&c.area, &new.area, gap)) {
            let old = out.swap_remove(i);
            new.area = union(new.area, old.area);
            new.images += old.images;
            new.free += old.free;
            new.square += old.square;
            new.rules += old.rules;
        }
        out.push(new);
    };
    for m in &scan.page.marks {
        let a = m.area;
        if (width(&a) > w * 0.88 && height(&a) > h * 0.8) || on_text(m) {
            continue;
        }
        // A cropped-off strip at the very edge is decoration.
        if a[2] < w * 0.03 || a[0] > w * 0.97 || a[3] < h * 0.03 || a[1] > h * 0.97 {
            continue;
        }
        if !m.image
            && (height(&a) <= 2.5 && width(&a) >= 25.0 || width(&a) <= 2.5 && height(&a) >= 25.0)
            && m.square
        {
            rules.push(a);
            continue;
        }
        if out.len() > 1500 {
            break;
        }
        let one = Cluster {
            area: a,
            images: usize::from(m.image),
            free: usize::from(!m.square),
            square: usize::from(m.square && !m.image),
            rules: 0,
        };
        join(&mut out, one, 7.0);
    }
    // Axes and frames belong to the drawing they touch.
    loop {
        let before = rules.len();
        rules.retain(|r| {
            let found = out.iter_mut().find(|c| {
                near(&c.area, r, 5.0)
                    && (c.images > 0 || c.free > 0 || c.square > 1)
                    && width(r) <= width(&c.area).max(60.0) * 2.2
                    && height(r) <= height(&c.area).max(60.0) * 2.2
            });
            if let Some(c) = found {
                c.area = union(c.area, *r);
                c.rules += 1;
                return false;
            }
            true
        });
        if rules.len() == before {
            break;
        }
    }
    // Lines that cross each other make a drawing or a grid.
    let upright = |r: &Area| height(r) > width(r);
    if rules.iter().any(upright) && rules.iter().any(|r| !upright(r)) && rules.len() < 2000 {
        let mut grids: Vec<Cluster> = vec![];
        for r in &rules {
            join(&mut grids, Cluster { area: *r, images: 0, free: 0, square: 0, rules: 1 }, 2.0);
        }
        for g in grids {
            let crossed = |r: &Area| near(&g.area, r, 0.5);
            if g.rules >= 3 && rules.iter().any(|r| upright(r) && crossed(r)) && height(&g.area) > 12.0 {
                rules.retain(|r| !crossed(r));
                join(&mut out, g, 4.0);
            }
        }
    }
    let mut merged = vec![];
    for c in out {
        join(&mut merged, c, 7.0);
    }
    (merged, rules.into_iter().filter(|r| !upright(r)).collect())
}

pub(crate) fn find(lines: Vec<Line>, pages: &[Page], metrics: &Metrics) -> (Vec<Line>, Vec<Region>) {
    let mut by_page: HashMap<u32, Vec<Line>> = HashMap::new();
    for line in lines {
        by_page.entry(line.page).or_default().push(line);
    }
    // How wide a full line of running text is.
    let mut widths: Vec<f64> = by_page
        .values()
        .flatten()
        .filter(|l| (half(l.size) - metrics.body).abs() <= 1 && !l.code && words(l) >= 5)
        .map(|l| l.x1 - l.x0)
        .collect();
    widths.sort_by(f64::total_cmp);
    let column = widths.get(widths.len() * 3 / 4).copied().unwrap_or(300.0);
    let mut out = vec![];
    let mut regions = vec![];
    let mut known = None;
    let mut outline = Outline::default();
    for page in pages {
        let lines = by_page.remove(&page.number).unwrap_or_default();
        if let Some(mut entries) = contents(&lines, metrics, pages.len(), &mut outline) {
            out.append(&mut entries);
            continue;
        }
        let mut found = vec![];
        let mut rest = scan_page(page, lines, metrics, column, &mut known, &mut found);
        for region in found {
            rest.push(placeholder(&region, regions.len(), metrics));
            regions.push(region);
        }
        // Lines of one direction stay together.
        rest.sort_by_key(|l| l.turn);
        out.append(&mut rest);
    }
    (out, regions)
}

/// Reads the page number at the end of a row of a table of contents: "xiii" or "214".
pub(crate) fn page_number(text: &str) -> Option<(&str, i64)> {
    let (title, number) = text.trim_end().rsplit_once(|c: char| c.is_whitespace() || c == '.')?;
    let title = title.trim_end_matches(|c: char| c.is_whitespace() || matches!(c, '.' | '·' | '…'));
    let value = match number.parse::<u32>() {
        Ok(n) => i64::from(n),
        // Front matter comes before page 1.
        Err(_) if !number.is_empty() && number.chars().all(|c| "ivxl".contains(c)) => 0,
        Err(_) => return None,
    };
    title.contains(char::is_alphabetic).then_some((title, value))
}

/// What earlier rows of a table of contents say about depth.
#[derive(Default)]
struct Outline {
    /// Left edge, depth, and whether the row has a number such as "4.2".
    known: Vec<(f64, usize, bool)>,
    /// Right edge of the last page.
    right: f64,
}

/// The rows of a page that is a table of contents. Their numbers grow down the page, which tells
/// them from an index or a table.
fn contents(lines: &[Line], metrics: &Metrics, pages: usize, outline: &mut Outline) -> Option<Vec<Line>> {
    if lines.len() < 5 || lines.iter().any(|l| l.turn != 0 || l.region.is_some()) {
        return None;
    }
    let mut table: Vec<Vec<&Line>> = rows(lines, (0..lines.len()).collect())
        .into_iter()
        .map(|row| {
            let mut row: Vec<&Line> = row.into_iter().map(|i| &lines[i]).collect();
            row.sort_by(|a, b| a.x0.total_cmp(&b.x0));
            row
        })
        .collect();
    let join =
        |row: &[&Line]| row.iter().flat_map(|l| l.text.split_whitespace()).collect::<Vec<_>>().join(" ");
    // The page's own title stays a heading.
    let mut title = vec![];
    while table.len() > 1
        && title.len() < 2
        && !starts_with_word(&join(&table[0]), "part")
        && !starts_with_word(&join(&table[0]), "chapter")
        && half(table[0][0].size) > metrics.body + 4
        && page_number(&join(&table[0])).is_none()
        && half(table[0][0].size) > half(table[1][0].size)
    {
        title.extend(table.remove(0).into_iter().cloned());
    }
    let mut out: Vec<Line> = vec![];
    for row in in_columns(table, &join) {
        let (first, x1) = (row[0], row[row.len() - 1].x1);
        let mut text = join(&row);
        // The running head, with a page number in a font without letter names.
        let unnamed = |c: char| matches!(c, '\u{e000}'..='\u{f8ff}' | '\u{fffd}');
        if !text.contains(char::is_alphanumeric) || (out.is_empty() && text.contains(unnamed)) {
            continue;
        }
        // "6.2Maintaining": a tab stop too narrow to be read as a space.
        let digits = text.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(0);
        if digits > 0 && text[digits..].starts_with(char::is_uppercase) {
            text.insert(digits, ' ');
        }
        // A long title continues on the next row, and so may its page number.
        if let Some(last) = out.last_mut()
            && page_number(&last.text).is_none()
            && (text.chars().all(|c| c.is_ascii_digit())
                || text.starts_with(char::is_lowercase)
                || last.text.ends_with(['-', '–', ',', ':'])
                || [" and", " of", " the", " for", " to", " in", " with"]
                    .iter()
                    .any(|w| last.text.ends_with(w))
                || (section(&last.text) >= 2
                    && section(&text) == 0
                    && half(last.size) == half(first.size)
                    && first.x0 > last.x0 + 2.0))
        {
            let space = if last.text.ends_with('–') { "" } else { " " };
            last.text = format!("{}{space}{text}", last.text);
            last.x1 = last.x1.max(x1);
            continue;
        }
        out.push(Line {
            text,
            glyphs: vec![],
            x1,
            code: false,
            bold: false,
            entry: Some(0),
            ..first.clone()
        });
    }
    let numbers: Vec<i64> = out.iter().filter_map(|l| Some(page_number(&l.text)?.1)).collect();
    let growing = numbers.windows(2).filter(|w| w[0] <= w[1]).count();
    if numbers.len() < 5
        || numbers.len() * 10 < out.len() * 7
        || growing * 10 < (numbers.len() - 1) * 9
        || numbers.first() == numbers.last()
        || numbers.iter().any(|n| *n > pages as i64 + 100)
    {
        return None;
    }
    // Left and right pages have different margins.
    let right = out.iter().map(|l| l.x1).fold(0.0, f64::max);
    let shift = right - outline.right;
    outline.known.iter_mut().for_each(|k| k.0 += shift);
    outline.right = right;
    let mut previous = None;
    for line in &mut out {
        // The row of dots that leads to the page number.
        if let Some((title, _)) = page_number(&line.text) {
            let number = line.text.rsplit(|c: char| c.is_whitespace() || c == '.').next().unwrap_or_default();
            line.text = format!("{title} {number}");
        }
        let numbered = section(&line.text);
        let word = line.text.split_whitespace().next().unwrap_or_default();
        let part = starts_with_word(&line.text, "part") || word.chars().all(|c| "IVX".contains(c));
        let depth = if numbered > 0 {
            numbered
        } else if part {
            0
        } else if starts_with_word(&line.text, "chapter") || previous == Some(0) {
            1
        } else {
            let near = outline.known.iter().rev().find(|k| (k.0 - line.x0).abs() < line.size * 0.5);
            // Otherwise the row belongs under the closest one that starts further left.
            let mut left: Option<&(f64, usize, bool)> = None;
            for k in outline.known.iter().rev().filter(|k| k.0 < line.x0) {
                if left.is_none_or(|l| k.0 > l.0 + 1.0) {
                    left = Some(k);
                }
            }
            match (near, left) {
                (Some(k), _) => k.1,
                // "Summary" lines up with the titles of "9.7" and "9.8", not below them.
                (None, Some(k)) if k.2 && k.1 >= 2 && line.x0 - k.0 < line.size * 4.0 => k.1,
                (None, Some(k)) => k.1 + 1,
                (None, None) => 1,
            }
        };
        outline.known.push((line.x0, depth, numbered > 0));
        line.entry = Some(depth);
        previous = Some(depth);
    }
    let extra = outline.known.len().saturating_sub(200);
    outline.known.drain(..extra);
    title.append(&mut out);
    Some(title)
}

fn starts_with_word(text: &str, word: &str) -> bool {
    text.split_whitespace().next().is_some_and(|w| w.eq_ignore_ascii_case(word))
}

/// How many parts the number before a title has: 2 for "4.2 Strassen's algorithm", 0 without one.
fn section(text: &str) -> usize {
    let start = text.trim_start_matches(|c: char| !c.is_alphanumeric());
    let Some((word, _)) = start.split_once(char::is_whitespace) else { return 0 };
    let mut parts = word.trim_end_matches('.').split('.');
    let digits = |p: &str| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit());
    let first = parts.next().unwrap_or_default();
    let rest = parts.clone().count();
    let letter = rest > 0 && first.len() == 1 && first.chars().all(|c| c.is_ascii_uppercase());
    if (digits(first) || letter) && parts.all(digits) { rest + 1 } else { 0 }
}

/// Puts the rows of a contents page set in two columns in reading order. Larger rows, such as
/// chapter names, run across both columns and end them.
fn in_columns<'a>(table: Vec<Vec<&'a Line>>, join: &dyn Fn(&[&Line]) -> String) -> Vec<Vec<&'a Line>> {
    let left = table.iter().map(|r| r[0].x0).fold(f64::INFINITY, f64::min);
    let right = table.iter().flatten().map(|l| l.x1).fold(0.0, f64::max);
    // A row that goes on after a page number holds two entries.
    let starts: Vec<f64> = table
        .iter()
        .filter_map(|row| {
            (1..row.len())
                .find(|i| {
                    row[*i].x0 > left + (right - left) * 0.35
                        && row[*i].text.contains(char::is_alphabetic)
                        && page_number(&join(&row[..*i])).is_some_and(|(_, n)| n > 0)
                })
                .map(|i| row[i].x0)
        })
        .collect();
    if starts.len() < 4 {
        return table;
    }
    let split = starts.into_iter().fold(f64::INFINITY, f64::min) - 2.0;
    let mut sizes: HashMap<i32, usize> = HashMap::new();
    table.iter().flatten().for_each(|l| *sizes.entry(half(l.size) as i32).or_default() += 1);
    let usual = sizes.into_iter().max_by_key(|(size, n)| (*n, *size)).map_or(0, |(size, _)| size);
    let (mut out, mut beside) = (vec![], vec![]);
    // Long numbers such as "10.12" hang a little to the left.
    let over = |l: &Line| l.x0 >= split - l.size * 1.5;
    for row in table {
        let text = join(&row);
        let named = page_number(&text).is_none_or(|(t, _)| !t.contains(' '))
            && (row[0].bold || starts_with_word(&text, "part") || starts_with_word(&text, "chapter"));
        let larger = half(row[0].size) as i32 > usual;
        if named || larger || row.iter().any(|l| !over(l) && l.x1 > split + 4.0) {
            out.append(&mut beside);
            out.push(row);
            continue;
        }
        let (first, second): (Vec<&Line>, Vec<&Line>) = row.into_iter().partition(|l| !over(l));
        if !first.is_empty() {
            out.push(first);
        }
        if !second.is_empty() {
            beside.push(second);
        }
    }
    out.append(&mut beside);
    out
}

fn placeholder(region: &Region, index: usize, metrics: &Metrics) -> Line {
    let a = region.area;
    Line {
        text: "\u{fffc}".into(),
        glyphs: vec![],
        page: region.page,
        turn: 0,
        x0: a[0],
        x1: a[2],
        y: (a[1] + a[3]) / 2.0,
        size: metrics.body as f64 / 2.0,
        code: false,
        bold: false,
        gapped: false,
        top: a[1],
        bottom: a[3],
        listing: false,
        region: Some(index),
        note: None,
        entry: None,
    }
}

fn scan_page(
    page: &Page,
    lines: Vec<Line>,
    metrics: &Metrics,
    column: f64,
    known: &mut Option<f64>,
    out: &mut Vec<Region>,
) -> Vec<Line> {
    // Positions are only comparable on pages that read upright.
    if page.rotated || page.failed {
        return lines;
    }
    let letters: usize = lines.iter().map(|l| l.text.chars().filter(|c| c.is_alphanumeric()).count()).sum();
    let covering = page
        .marks
        .iter()
        .any(|m| m.image && width(&m.area) > page.width * 0.85 && height(&m.area) > page.height * 0.8);
    let full = [0.0, 0.0, page.width, page.height];
    if page.width <= 0.0 || page.height <= 0.0 {
        return lines;
    }
    // Covers and picture pages, and pages whose letters cannot be identified.
    if (letters < 200 && covering && !page.hidden_text)
        || (lines.is_empty() && !page.marks.is_empty())
        || page.unreadable
    {
        let text = lines.iter().map(|l| l.text.trim()).collect::<Vec<_>>().join(" ");
        out.push(Region {
            page: page.number,
            kind: Kind::WholePage,
            area: full,
            caption: vec![],
            text,
            grid: None,
        });
        return vec![];
    }
    // Recognized text sits invisibly on top of the scan; the scan itself is not a figure.
    if page.hidden_text && covering {
        return lines;
    }
    let lines = gather(lines);
    let mut scan = PageScan {
        page,
        lines: &lines,
        metrics,
        size: metrics.body as f64 / 2.0,
        body: vec![false; lines.len()],
        taken: lines.iter().map(|l| l.turn != 0).collect(),
    };
    mark_body(&mut scan, column);
    let first = out.len();
    figures(&mut scan, known, out);
    let mut code = vec![false; lines.len()];
    let mut notes: HashMap<usize, String> = HashMap::new();
    formulas(&mut scan, known, &mut code, out);
    footnotes(&scan, &mut notes);
    let taken = scan.taken;
    // A picture may not repeat lines that stay in the text.
    for region in &mut out[first..] {
        for (line, gone) in lines.iter().zip(&taken) {
            if *gone || line.x1 < region.area[0] || line.x0 > region.area[2] {
                continue;
            }
            let (top, bottom) = (line.y - line.size * 0.75, line.y + line.size * 0.22);
            let middle = (region.area[1] + region.area[3]) / 2.0;
            if bottom > region.area[1] && line.y < middle && bottom - region.area[1] < line.size {
                region.area[1] = bottom;
            } else if top < region.area[3] && line.y > middle && region.area[3] - top < line.size {
                region.area[3] = top;
            }
        }
    }
    // Sideways lettering inside a picture is part of it.
    let mut sideways: HashSet<usize> = HashSet::new();
    for (i, line) in lines.iter().enumerate().filter(|(_, l)| l.turn != 0) {
        let (along, across) = ((line.x0 + line.x1) / 2.0, line.y - line.size * 0.3);
        let (x, y) = match line.turn {
            1 => (page.width - across, along),
            2 => (page.width - along, page.height - across),
            _ => (across, page.height - along),
        };
        let holder = out[first..]
            .iter_mut()
            .find(|r| x >= r.area[0] && x <= r.area[2] && y >= r.area[1] && y <= r.area[3]);
        if let Some(region) = holder {
            region.text = format!("{} {}", region.text, line.text.trim()).trim().to_owned();
            sideways.insert(i);
        }
    }
    let mut kept = vec![];
    for (i, mut line) in lines.into_iter().enumerate() {
        if (taken[i] && line.turn == 0) || sideways.contains(&i) {
            continue;
        }
        if code[i] {
            line.code = true;
            line.listing = true;
        }
        line.note = notes.remove(&i);
        kept.push(line);
    }
    kept
}

/// Roots, sums and stacked numbers inside a sentence come loose from it, since they are taller or
/// sit higher than the words. Puts them back at their place in the line.
fn gather(mut lines: Vec<Line>) -> Vec<Line> {
    // A wide gap may have split the sentence, so its parts are judged together.
    let sentence = |l: &Line| {
        let row = || lines.iter().filter(|o| o.turn == 0 && (o.y - l.y).abs() < l.size * 0.2);
        let (letters, visible) = row().map(prose).fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
        l.turn == 0
            && !l.code
            && l.region.is_none()
            && row().map(words).sum::<usize>() >= 3
            && letters * 100 >= visible * 45
    };
    let loose = |l: &Line| {
        let symbols = l.text.chars().filter(|c| !c.is_whitespace()).count();
        l.turn == 0
            && !l.code
            && l.region.is_none()
            && (1..=6).contains(&symbols)
            && l.glyphs
                .iter()
                .any(|g| g.style.math || l.text[g.start..].starts_with(|c: char| c.is_ascii_digit()))
            && !starts_with_bullet(&l.text)
            && prose(l).0 == 0
    };
    let hosts: Vec<usize> = (0..lines.len()).filter(|i| sentence(&lines[*i]) && !loose(&lines[*i])).collect();
    let mut parts: Vec<(usize, usize)> = vec![];
    for i in (0..lines.len()).filter(|i| loose(&lines[*i])) {
        let part = area_of(&lines[i]);
        let shared = |h: usize| {
            let host = area_of(&lines[h]);
            (host[3].min(part[3]) - host[1].max(part[1])) / height(&host).min(height(&part)).max(1.0)
        };
        let host = hosts
            .iter()
            .copied()
            .filter(|h| {
                let host = &lines[*h];
                // Inside the line, or a sign right before its first word.
                let inside = part[0] >= host.x0 - host.size * 3.0 && part[2] <= host.x1 + host.size * 0.5;
                // The sentence leaves room for it. Limits may stand above each other.
                let covered = host.glyphs.iter().enumerate().any(|(g, glyph)| {
                    let end = host.glyphs.get(g + 1).map_or(host.text.len(), |n| n.start);
                    let right = glyph.x + f64::from(glyph.width) / 1000.0 * host.size;
                    let shared = right.min(part[2]) - glyph.x.max(part[0]);
                    glyph.style.script == 0
                        && !host.text[glyph.start..end].trim().is_empty()
                        && shared > host.size * 0.15
                });
                inside && !covered
            })
            .max_by(|a, b| shared(*a).total_cmp(&shared(*b)));
        if let Some(h) = host.filter(|h| shared(*h) >= 0.35) {
            parts.push((i, h));
        }
    }
    parts.sort_by(|a, b| lines[a.0].x0.total_cmp(&lines[b.0].x0));
    for (i, h) in &parts {
        let part = lines[*i].clone();
        let host = &mut lines[*h];
        let tall = part.text.contains(['∑', '∏', '∫', '√', '(', ')', '[', ']', '⌊', '⌋', '⌈', '⌉', '{', '}']);
        let raise = host.y - part.y;
        let script = match raise {
            _ if tall => 0,
            r if r > host.size * 0.2 => 1,
            r if r < -host.size * 0.1 => -1,
            _ => 0,
        };
        let at = host
            .glyphs
            .iter()
            .position(|n| {
                // Upper limits come before lower ones that start at the same place.
                match (script, n.style.script) {
                    (1, -1) => n.x > part.x0 - host.size * 0.4,
                    (-1, 1) => false,
                    _ => n.x > part.x0,
                }
            })
            .unwrap_or(host.glyphs.len());
        let mut start = host.glyphs.get(at).map_or(host.text.len(), |n| n.start);
        let mut new = vec![];
        let from = start;
        for (g, glyph) in part.glyphs.iter().enumerate() {
            let end = part.glyphs.get(g + 1).map_or(part.text.len(), |n| n.start);
            let text = part.text[glyph.start..end].trim();
            if text.is_empty() {
                continue;
            }
            host.text.insert_str(start, text);
            let mut glyph = *glyph;
            glyph.start = start;
            if script != 0 {
                glyph.style.script = script;
            } else if tall && raise > host.size * 0.3 && glyph.style.script == -1 {
                // Tall signs hang from their top, so what looks lowered next to them is raised.
                glyph.style.script = 1;
            }
            start += text.len();
            new.push(glyph);
        }
        host.glyphs[at..].iter_mut().for_each(|n| n.start += start - from);
        host.glyphs.splice(at..at, new);
        host.x0 = host.x0.min(part.x0);
        host.x1 = host.x1.max(part.x1);
    }
    let gone: HashSet<usize> = parts.iter().map(|p| p.0).collect();
    lines.into_iter().enumerate().filter(|(i, _)| !gone.contains(i)).map(|(_, l)| l).collect()
}

/// Tells running text from labels. Short lines count when they continue a paragraph.
fn mark_body(scan: &mut PageScan<'_>, column: f64) {
    let lines = scan.lines;
    let mut order: Vec<usize> = (0..lines.len()).filter(|i| !scan.taken[*i]).collect();
    order.sort_by(|a, b| lines[*a].y.total_cmp(&lines[*b].y));
    for i in &order {
        let line = &lines[*i];
        let (letters, visible) = prose(line);
        scan.body[*i] = (half(line.size) - scan.metrics.body).abs() <= 1
            && !line.code
            && line.x1 - line.x0 >= column * 0.5
            && words(line) >= 3
            && letters * 100 >= visible * 45;
    }
    for (at, i) in order.iter().enumerate() {
        if !scan.body[*i] {
            continue;
        }
        let line = &lines[*i];
        for j in &order[at + 1..] {
            let next = &lines[*j];
            let gap = next.y - line.y;
            if gap > scan.metrics.leading * 1.2 {
                break;
            }
            let (letters, visible) = prose(next);
            let follows = gap > line.size * 0.6
                && (half(next.size) - half(line.size)).abs() <= 1
                && next.x0 >= line.x0 - scan.size * 2.5
                && next.x0 <= line.x0 + 3.0
                // Not a tall bracket of a formula.
                && next.text.chars().any(char::is_alphanumeric)
                // Nor the upper half of a fraction.
                && (letters > 0
                    || next.text.trim_end().ends_with('.')
                    || !next.glyphs.iter().any(|g| g.style.math))
                && !next.code
                && (letters * 100 >= visible * 30 || next.x1 - next.x0 < column * 0.6);
            if follows {
                scan.body[*j] = true;
            }
        }
    }
}

fn figures(scan: &mut PageScan<'_>, known: &mut Option<f64>, out: &mut Vec<Region>) {
    let (mut shapes, mut rules) = clusters(scan);
    let captions: Vec<(&'static str, Vec<usize>)> = scan.free().filter_map(|i| scan.caption(i)).collect();
    if shapes.is_empty() && rules.is_empty() {
        return;
    }
    let lines = scan.lines;
    // Boxes around text, such as notes and code panels, are not pictures.
    shapes.retain(|c| {
        if c.images == 0 && c.free > c.square + c.rules && c.free >= 4 {
            return true;
        }
        let inside: Vec<usize> = scan.free().filter(|i| holds(&c.area, &lines[*i], 0.0)).collect();
        // Drawings with arrows may have short labels in a code font.
        let panel = |l: &Line| l.code && (c.free == 0 || l.text.trim().len() >= 12);
        let sentences =
            inside.iter().filter(|i| scan.body[**i] || panel(&lines[**i]) || words(&lines[**i]) >= 6).count();
        let enough = if c.images > 0 { 3 } else { 1 };
        !(sentences >= enough && sentences * 10 >= inside.len() * 4)
    });
    let everything: Vec<usize> = scan.free().collect();
    let gutter = crate::pdf::gutter(lines, &everything, *known);
    let side = |a: &Area| match gutter {
        Some(x) if a[2] <= x => 1,
        Some(x) if a[0] >= x - 1.0 => 2,
        _ => 3,
    };
    let caption_lines: HashSet<usize> = captions.iter().flat_map(|c| c.1.iter().copied()).collect();
    let mut used = vec![false; shapes.len()];
    for (kind, members) in &captions {
        if matches!(*kind, "equation" | "listing") || members.iter().any(|i| scan.taken[*i]) {
            continue;
        }
        let area = members.iter().map(|i| area_of(&lines[*i])).reduce(union).unwrap_or_default();
        let here = side(&area);
        let beside = |a: &Area| here == 3 || side(a) == 3 || side(a) == here;
        // Program text next to a drawing is not part of it, unlike short labels in a code font.
        let listing = |l: &Line| {
            l.code && l.text.trim().len() >= 12 && !shapes.iter().any(|c| near(&c.area, &area_of(l), -1.0))
        };
        // The nearest running text, heading or other caption ends the space a figure can take.
        let stops = |i: &usize| {
            !members.contains(i)
                && beside(&area_of(&lines[*i]))
                && (scan.barrier(*i) || caption_lines.contains(i) || listing(&lines[*i]))
                && !shapes.iter().any(|c| c.images + c.free > 0 && holds(&c.area, &lines[*i], 0.0))
        };
        let above =
            scan.free().filter(stops).map(|i| lines[i].y).filter(|y| *y < area[1]).fold(0.0, f64::max);
        let below = scan
            .free()
            .filter(stops)
            .map(|i| lines[i].y - lines[i].size)
            .filter(|y| *y > area[3] - 2.0)
            .fold(scan.page.height, f64::min);
        let zones = [
            [0.0, above, scan.page.width, area[1] + 2.0],
            [0.0, area[3] - 2.0, scan.page.width, below + 1.0],
        ];
        let zones = if *kind == "table" { [zones[1], zones[0]] } else { zones };
        for zone in zones {
            let inside = |a: &Area| {
                let middle = (a[1] + a[3]) / 2.0;
                middle > zone[1] && middle < zone[3] && beside(a)
            };
            let mine: Vec<usize> =
                (0..shapes.len()).filter(|i| !used[*i] && inside(&shapes[*i].area)).collect();
            let lines_here: Vec<Area> = rules.iter().filter(|r| inside(r)).copied().collect();
            let drawn = mine.iter().any(|i| height(&shapes[*i].area) > 14.0);
            if !drawn && lines_here.len() < 2 {
                continue;
            }
            let mut whole =
                mine.iter().map(|i| shapes[*i].area).chain(lines_here.iter().copied()).reduce(union);
            let Some(region) = whole.as_mut() else { continue };
            let mut members_in: Vec<usize> = vec![];
            // A table with rules above and below ends at them.
            let frame = lines_here
                .iter()
                .copied()
                .reduce(union)
                .filter(|_| *kind == "table" && lines_here.len() >= 3);
            loop {
                let next = scan.free().find(|i| {
                    let line = &lines[*i];
                    !members.contains(i)
                        && !members_in.contains(i)
                        && inside(&area_of(line))
                        && !stops(i)
                        && frame.is_none_or(|f| line.y > f[1] - 1.0 && line.y < f[3] + line.size * 0.5)
                        && near(region, &area_of(line), scan.metrics.leading * 1.6)
                });
                let Some(i) = next else { break };
                *region = union(*region, area_of(&lines[i]));
                members_in.push(i);
            }
            let region = *region;
            let free = mine.iter().map(|i| shapes[*i].free + shapes[*i].images).sum::<usize>();
            let tabular = *kind == "table" || free == 0;
            let grid = if tabular {
                let mut bars: Vec<Area> = lines_here.clone();
                bars.extend(
                    scan.page.marks.iter().filter(|m| m.square && height(&m.area) < 2.5).map(|m| m.area),
                );
                bars.retain(|r| near(&region, r, 1.0) && width(r) > width(&region) * 0.4);
                grid(lines, &members_in, &bars)
            } else {
                None
            };
            let kind = if *kind == "table" || grid.is_some() { Kind::Table } else { Kind::Figure };
            mine.iter().for_each(|i| used[*i] = true);
            rules.retain(|r| !inside(r));
            push(scan, kind, region, &members_in, members, grid, out);
            break;
        }
    }
    // Pictures without a caption.
    for (i, c) in shapes.iter().enumerate() {
        if used[i] {
            continue;
        }
        let (w, h) = (width(&c.area), height(&c.area));
        let text_beside = scan.free().any(|i| {
            let l = &lines[i];
            l.y > c.area[1] && l.y - l.size * 0.5 < c.area[3] && l.x0 >= c.area[2] && l.x0 - c.area[2] < 60.0
        });
        // Icons that mark tips and warnings.
        let icon = w < 85.0 && h < 85.0 && text_beside;
        let picture = c.images > 0 && w >= 30.0 && h >= 30.0;
        let drawing = c.free + c.square + c.rules >= 4 && c.free > 0 && w >= 50.0 && h >= 30.0;
        let boxes = c.square + c.rules >= 6 && w >= 70.0 && h >= 40.0;
        if icon || !(picture || drawing || boxes) {
            continue;
        }
        let mut area = c.area;
        let mut inside: Vec<usize> = vec![];
        loop {
            let next = scan.free().find(|i| {
                let l = &lines[*i];
                let label = !scan.barrier(*i)
                    && !caption_lines.contains(i)
                    && l.x1 - l.x0 < width(&area) * 0.8
                    && near(&area, &area_of(l), scan.size * 0.9);
                !inside.contains(i) && (holds(&area, l, 0.0) || label)
            });
            let Some(i) = next else { break };
            area = union(area, area_of(&lines[i]));
            inside.push(i);
        }
        let tabular = if c.free == 0 && c.images == 0 {
            let bars: Vec<Area> = scan
                .page
                .marks
                .iter()
                .filter(|m| m.square && height(&m.area) < 2.5 && near(&area, &m.area, 1.0))
                .map(|m| m.area)
                .filter(|r| width(r) > width(&area) * 0.4)
                .collect();
            grid(lines, &inside, &bars)
        } else {
            None
        };
        let kind = if tabular.is_some() { Kind::Table } else { Kind::Figure };
        // Forms and decorated pages are mostly text, and text must stay text.
        let written: usize = inside.iter().map(|i| lines[*i].text.split_whitespace().count()).sum();
        if tabular.is_none() && written > 40 {
            if c.images == 0 {
                continue;
            }
            (area, inside) = (c.area, vec![]);
        }
        push(scan, kind, area, &inside, &[], tabular, out);
    }
    // Tables drawn with horizontal rules only.
    rules.sort_by(|a, b| a[1].total_cmp(&b[1]));
    while let Some(top) = rules.first().copied() {
        let same = |r: &Area| (r[0] - top[0]).abs() < 4.0 && (r[2] - top[2]).abs() < 4.0;
        let stack: Vec<Area> = rules.iter().copied().filter(same).collect();
        rules.retain(|r| !same(r));
        if stack.len() < 3 {
            continue;
        }
        let area = stack.iter().copied().reduce(union).unwrap_or(top);
        let inside: Vec<usize> = scan.free().filter(|i| holds(&area, &lines[*i], 0.0)).collect();
        if let Some(cells) = grid(lines, &inside, &stack) {
            push(scan, Kind::Table, area, &inside, &[], Some(cells), out);
        }
    }
    if gutter.is_some() {
        *known = gutter;
    }
}

fn push(
    scan: &mut PageScan<'_>,
    kind: Kind,
    area: Area,
    inside: &[usize],
    caption: &[usize],
    grid: Option<Grid>,
    out: &mut Vec<Region>,
) {
    let mut text = String::new();
    for row in rows(scan.lines, inside.to_vec()) {
        for i in row {
            let words = scripted(&scan.lines[i]);
            if !text.is_empty() {
                text.push(' ');
            }
            text.push_str(words.trim());
        }
    }
    inside.iter().chain(caption).for_each(|i| scan.taken[*i] = true);
    let pad = if kind == Kind::Equation { 1.5 } else { 3.0 };
    let area = [
        (area[0] - pad).max(0.0),
        (area[1] - pad).max(0.0),
        (area[2] + pad).min(scan.page.width),
        (area[3] + pad).min(scan.page.height),
    ];
    if width(&area) < 2.0 || height(&area) < 2.0 {
        return;
    }
    let caption = caption.iter().map(|i| scan.lines[*i].clone()).collect();
    out.push(Region { page: scan.page.number, kind, area, caption, text, grid });
}

/// Text with raised and lowered parts written as ^ and _.
pub(crate) fn scripted(line: &Line) -> String {
    let mut out = String::new();
    let mut level = 0;
    for (i, glyph) in line.glyphs.iter().enumerate() {
        let end = line.glyphs.get(i + 1).map_or(line.text.len(), |g| g.start);
        if glyph.style.script != level {
            level = glyph.style.script;
            while out.ends_with(' ') && level != 0 {
                out.pop();
            }
            match level {
                1 => out.push('^'),
                -1 => out.push('_'),
                _ => {}
            }
        }
        out.push_str(&line.text[glyph.start..end]);
    }
    out
}

/// Rebuilds rows and columns. Gives up rather than guess when cells do not line up.
fn grid(lines: &[Line], inside: &[usize], rules: &[Area]) -> Option<Grid> {
    if inside.len() < 4 || inside.len() > 3000 {
        return None;
    }
    if inside.iter().any(|i| lines[*i].text.contains(|c| matches!(c, '\u{fffd}' | '\u{e000}'..='\u{f8ff}'))) {
        return None;
    }
    let mut spans: Vec<(f64, f64)> = inside.iter().map(|i| (lines[*i].x0, lines[*i].x1)).collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut columns: Vec<(f64, f64)> = vec![];
    for (x0, x1) in spans {
        match columns.last_mut() {
            Some(c) if x0 <= c.1 + 1.0 => c.1 = c.1.max(x1),
            _ => columns.push((x0, x1)),
        }
    }
    if !(2..=14).contains(&columns.len()) {
        return None;
    }
    let mut ys: Vec<f64> = rules.iter().map(|r| r[1]).collect();
    ys.sort_by(f64::total_cmp);
    ys.dedup_by(|a, b| (*a - *b).abs() < 3.0);
    let text = rows(lines, inside.to_vec());
    let between = |a: f64, b: f64| ys.iter().any(|y| *y > a && *y < b);
    let first_y = lines[text[0][0]].y;
    let last_y = lines[text.last()?[0]].y;
    let inner = ys.iter().filter(|y| **y > first_y && **y < last_y).count();
    // With a rule between most rows, the rules say where rows end.
    let ruled = inner >= 2 && inner * 3 >= text.len();
    let mut out: Vec<Vec<Vec<Line>>> = vec![];
    let mut headers = 0;
    let mut last = f64::NEG_INFINITY;
    for row in &text {
        let y = lines[row[0]].y;
        let mut cells: Vec<Vec<Line>> = vec![vec![]; columns.len()];
        for i in row {
            let at = columns.iter().position(|c| lines[*i].x0 >= c.0 - 0.5 && lines[*i].x1 <= c.1 + 0.5)?;
            cells[at].push(lines[*i].clone());
        }
        let cut = between(last, y);
        if cut && headers == 0 && !out.is_empty() {
            headers = out.len();
        }
        let wrapped = !cut && (ruled || (cells[0].is_empty() && y - last < lines[row[0]].size * 1.5));
        match out.last_mut() {
            Some(previous) if wrapped => {
                previous.iter_mut().zip(cells).for_each(|(p, c)| p.extend(c));
            }
            _ => out.push(cells),
        }
        last = y;
    }
    let bold = |row: &Vec<Vec<Line>>| row.iter().flatten().all(|l| l.bold);
    if headers == 0 || headers > 2 || headers >= out.len() {
        headers = usize::from(bold(&out[0]) && !out.iter().all(bold));
    }
    let filled = out.iter().flatten().filter(|c| !c.is_empty()).count();
    (out.len() >= 2 && filled * 10 >= out.len() * columns.len() * 6).then_some(Grid { rows: out, headers })
}

/// What a row of a page looks like when formulas are searched for.
#[derive(Clone, Copy, PartialEq)]
enum Row {
    Text,
    Formula,
    /// Too little to tell: limits, signs, parts of fractions.
    Loose,
}

/// Finds display formulas and numbered algorithms, one column at a time.
fn formulas(scan: &mut PageScan<'_>, known: &mut Option<f64>, code: &mut [bool], out: &mut Vec<Region>) {
    let lines = scan.lines;
    let mut groups = vec![];
    let indexes: Vec<usize> = scan.free().collect();
    let found = columns(lines, indexes, *known, 0, &mut groups);
    *known = found.or(*known);
    for group in groups {
        let table = rows(lines, group);
        algorithms(scan, &table, code);
        let mut kinds: Vec<Row> = table
            .iter()
            .map(|row| {
                let blocked = row.iter().any(|i| code[*i] || lines[*i].code || scan.barrier(*i));
                let captioned = row.iter().any(|i| label(&lines[*i].text).is_some() || step(&lines[*i].text));
                let (letters, visible) =
                    row.iter().map(|i| prose(&lines[*i])).fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
                let math = row.iter().flat_map(|i| &lines[*i].glyphs).filter(|g| g.style.math).count();
                let operators: usize = row.iter().map(|i| signs(&lines[*i])).sum();
                if blocked || captioned || letters * 100 > visible * 40 {
                    Row::Text
                } else if visible >= 3
                    && (math >= 2 && operators >= 1 || operators >= 2 || (operators == 1 && visible < 60))
                {
                    Row::Formula
                } else if visible <= 40 {
                    Row::Loose
                } else {
                    Row::Text
                }
            })
            .collect();
        let extent =
            |row: &Vec<usize>| row.iter().map(|i| area_of(&lines[*i])).reduce(union).unwrap_or_default();
        let left = table
            .iter()
            .flatten()
            .filter(|i| scan.body[**i])
            .map(|i| lines[*i].x0)
            .fold(f64::INFINITY, f64::min);
        let right =
            table.iter().flatten().filter(|i| scan.body[**i]).map(|i| lines[*i].x1).fold(0.0, f64::max);
        // A line that fills the column in one piece is part of a sentence, however many signs it has.
        for (row, kind) in table.iter().zip(&mut kinds) {
            if let [only] = row[..]
                && lines[only].x0 < left + scan.size * 2.0
                && lines[only].x1 > right - scan.size * 2.0
            {
                *kind = Row::Text;
            }
        }
        worded(scan, &table, left, code, &mut kinds);
        let mut at = 0;
        while at < table.len() {
            if kinds[at] == Row::Text {
                at += 1;
                continue;
            }
            let mut end = at + 1;
            let mut area = extent(&table[at]);
            while end < table.len() && kinds[end] != Row::Text {
                let next = extent(&table[end]);
                if next[1] - area[3] > scan.size * 0.9 {
                    break;
                }
                area = union(area, next);
                end += 1;
            }
            let mut start = at;
            at = end;
            // Limits and signs level with the words of a neighbouring line belong to that sentence.
            let level = |text: &Vec<usize>, row: &Vec<usize>| {
                let (text, row) = (extent(text), extent(row));
                text[3].min(row[3]) - text[1].max(row[1]) > height(&row) * 0.5
            };
            while end < table.len() && end > start && level(&table[end], &table[end - 1]) {
                end -= 1;
            }
            while start > 0 && start < end && level(&table[start - 1], &table[start]) {
                start += 1;
            }
            let Some(mut area) = table[start..end].iter().map(extent).reduce(union) else { continue };
            // A sum may stand alone: "in the expression", then the sum on a line of its own.
            let sum = table[start..end].iter().flatten().any(|i| lines[*i].text.contains(['∑', '∏', '∫']));
            if !sum && !kinds[start..end].contains(&Row::Formula) {
                continue;
            }
            // Brackets, limits and fractions float above and below the line they belong to, so
            // spacing is measured from the fullest row near each end.
            let letters = |i: &usize| table[*i].iter().map(|l| lines[*l].glyphs.len()).sum::<usize>();
            let first = (start..end.min(start + 5)).rev().max_by_key(letters).unwrap_or(start);
            let last = (start.max(end.saturating_sub(5))..end).max_by_key(letters).unwrap_or(start);
            let y = |i: usize| lines[table[i][0]].y;
            let leading = scan.metrics.leading;
            let gap_above = if start == 0 { f64::INFINITY } else { y(first) - y(start - 1) };
            let gap_below = if end == table.len() { f64::INFINITY } else { y(end) - y(last) };
            let indented = left.is_finite() && area[0] > left + scan.size * 0.9;
            // Tall symbols inside a sentence come loose from it, but keep its line spacing.
            // Fractions and matrices take more room than any line of text.
            let above = if start == 0 { y(start) - leading } else { y(start - 1) };
            let below = if end == table.len() { y(end - 1) + leading } else { y(end) };
            let room = below - above;
            let tall = room >= leading * 2.6 && (end - start > 1 || height(&area) > scan.size * 1.8);
            let displayed = gap_above >= leading * 1.22 || (indented && gap_above >= leading * 1.1);
            if !tall && (!displayed || gap_below < leading * 0.95) {
                continue;
            }
            let members: Vec<usize> = table[start..end].iter().flatten().copied().collect();
            // Fraction bars and roots are drawn, not typed.
            for m in &scan.page.marks {
                if near(&area, &m.area, 1.5)
                    && height(&m.area) < height(&area) + 8.0
                    && width(&m.area) < column_width(scan)
                {
                    area = union(area, m.area);
                }
            }
            let rules: Vec<_> = scan
                .page
                .marks
                .iter()
                .map(|m| m.area)
                .filter(|m| height(m) < 1.5 && width(m) > 2.0 && near(&area, m, 1.5))
                .map(|m| (m[0], m[2], (m[1] + m[3]) / 2.0))
                .collect();
            let text = pdf_math::read(pdf_math::atoms(members.iter().map(|i| &lines[*i])), &rules);
            let made = out.len();
            push(scan, Kind::Equation, area, &members, &[], None, out);
            if let (Some(text), Some(region)) = (text, out.get_mut(made)) {
                region.text = text;
            }
        }
    }
}

/// "2. If the ..." begins an item of a list.
fn step(text: &str) -> bool {
    let rest = text.trim_start().trim_start_matches(|c: char| c.is_ascii_digit());
    let word = rest.strip_prefix(". ").filter(|_| rest.len() < text.trim_start().len());
    word.is_some_and(|w| {
        let mut chars = w.trim_start().chars();
        chars.next().is_some_and(char::is_uppercase) && chars.next().is_some_and(char::is_lowercase)
    })
}

/// Finds rows of display formulas that hold words, such as "1 if n is even" beside a brace or
/// "= E[X] (by linearity of expectation)".
fn worded(scan: &PageScan<'_>, table: &[Vec<usize>], left: f64, code: &[bool], kinds: &mut [Row]) {
    const RELATIONS: [char; 9] = ['=', '≤', '≥', '<', '>', '≡', '≈', '≠', '∼'];
    let lines = scan.lines;
    let leading = scan.metrics.leading;
    let right = table.iter().flatten().filter(|i| scan.body[**i]).map(|i| lines[*i].x1).fold(0.0, f64::max);
    struct Info {
        y: f64,
        x0: f64,
        x1: f64,
        /// Only signs and short names stand before the first relation sign.
        opens: bool,
        /// Begins with a relation sign.
        continues: bool,
        /// One case of a definition by cases.
        case: bool,
        /// Headings, lists, captions and code are never formulas.
        fixed: bool,
    }
    let info: Vec<Info> = table
        .iter()
        .map(|row| {
            let mut row: Vec<&usize> = row.iter().collect();
            row.sort_by(|a, b| lines[**a].x0.total_cmp(&lines[**b].x0));
            let text = row.iter().map(|i| lines[**i].text.trim()).collect::<Vec<_>>().join(" ");
            // Words, leaving out names with indexes such as "bij" and what stands in "Pr {...}".
            let plain = |t: &str| {
                let indexed = |w: &str| w.len() == 3 && w[1..].chars().all(|c| "ijkmnpqrst".contains(c));
                let outside = t.split('{').enumerate().map(|(i, p)| match p.rsplit_once('}') {
                    Some((_, after)) if i > 0 => after,
                    _ => p,
                });
                outside.flat_map(|p| p.split(|c: char| !c.is_alphabetic())).any(|w| {
                    w.chars().count() >= 3 && !indexed(w) && !FUNCTIONS.contains(&w.to_lowercase().as_str())
                })
            };
            let before = text.find(RELATIONS).map(|at| &text[..at]);
            let start = text.trim_start_matches(['{', ' ']);
            let fixed = row.iter().any(|i| {
                let l = &lines[**i];
                code[**i]
                    || l.code
                    || l.region.is_some()
                    || starts_with_bullet(&l.text)
                    || label(&l.text).is_some()
                    || scan.metrics.level(l).is_some()
            });
            let fixed = fixed || step(&text);
            let first = row[0];
            let head = lines[*first].glyphs.first().is_some_and(|g| g.style.math);
            Info {
                y: lines[*first].y,
                x0: lines[*first].x0,
                x1: row.iter().map(|i| lines[**i].x1).fold(0.0, f64::max),
                opens: before.is_some_and(|b| !plain(b) && b.chars().count() <= 40),
                continues: text.starts_with(RELATIONS) || text.starts_with("+ "),
                case: (text.contains("if ") || text.contains("otherwise"))
                    && (head || start.starts_with(|c: char| c.is_ascii_digit() || "−-∞".contains(c)))
                    && text.chars().count() <= 90,
                fixed,
            }
        })
        .collect();
    // Rows that could be formulas count as such for each other, then need a real one beside them.
    let inset = |row: &Info| row.x0 > left + scan.size * 1.5;
    let likely = |row: &Info| !row.fixed && inset(row) && (row.case || row.continues);
    for _ in 0..3 {
        for (i, row) in info.iter().enumerate() {
            if row.fixed || kinds[i] != Row::Text {
                continue;
            }
            // Limits of sums stand between the rows they belong to.
            let above = (0..i).rev().find(|n| kinds[*n] != Row::Loose);
            let below = (i + 1..info.len()).find(|n| kinds[*n] != Row::Loose);
            let gap = |n: usize| (row.y - info[n].y).abs();
            let formula = |n: usize| kinds[n] == Row::Formula;
            let beside =
                |n: Option<usize>, reach: f64| n.is_some_and(|n| formula(n) && gap(n) < leading * reach);
            let apart = |n: Option<usize>| n.is_none_or(|n| formula(n) || gap(n) >= leading * 1.22);
            // Cases stand together: "1 if ..." above "0 otherwise".
            let short = |row: &Info| row.x1 < right - scan.size * 2.0;
            let pair = |n: Option<usize>| {
                n.is_some_and(|n| info[n].case && !info[n].fixed && short(&info[n]) && gap(n) < leading * 1.7)
            };
            let case = row.case
                && (inset(row) || (row.opens && short(row)))
                && (beside(above, 1.7)
                    || beside(below, 1.7)
                    || (short(row)
                        && (pair(i.checked_sub(1)) || pair(Some(i + 1).filter(|n| *n < info.len())))));
            let next = row.continues && (inset(row) || apart(above)) && beside(above, 3.5);
            // The rest of a paragraph follows closely and fills its lines.
            let alone = row.opens
                && !row.continues
                && above.is_none_or(|n| gap(n) >= leading * 1.22)
                && (apart(below) || below.is_some_and(|n| likely(&info[n])))
                && (row.x1 < right - scan.size * 2.0 || beside(below, 2.2));
            if case || next || alone {
                kinds[i] = Row::Formula;
            }
        }
    }
}

fn column_width(scan: &PageScan<'_>) -> f64 {
    scan.lines.iter().zip(&scan.body).filter(|(_, b)| **b).map(|(l, _)| l.x1 - l.x0).fold(200.0, f64::max)
}

/// Rows numbered 1, 2, 3 ... with the number standing apart are the steps of an algorithm.
fn algorithms(scan: &PageScan<'_>, table: &[Vec<usize>], code: &mut [bool]) {
    let lines = scan.lines;
    // The step's number and the right edge of its digits. The step itself stands clear of them.
    let number = |row: &Vec<usize>| -> Option<(u32, f64)> {
        let first = &lines[row[0]];
        let digits: String = first.text.trim_start().chars().take_while(char::is_ascii_digit).collect();
        let n = digits.parse::<u32>().ok().filter(|_| digits.len() <= 3 && !first.code)?;
        let step = first.glyphs.iter().skip(digits.len()).find(|g| !first.text[g.start..].starts_with(' '));
        let start = match step {
            Some(g) => g.x,
            None => lines[*row.get(1)?].x0,
        };
        let edge = first.x0 + digits.len() as f64 * first.size * 0.5;
        let gap = start - edge;
        (gap > first.size * 0.45 && gap < first.size * 12.0).then_some((n, edge))
    };
    let mut at = 0;
    while at < table.len() {
        let Some((n, edge)) = number(&table[at]) else {
            at += 1;
            continue;
        };
        let mut members = table[at].clone();
        let (mut count, mut end, mut y) = (1, at + 1, lines[table[at][0]].y);
        while end < table.len() {
            let row = &table[end];
            let here = lines[row[0]].y;
            if here - y > scan.size * 2.4 {
                break;
            }
            match number(row) {
                Some((m, x)) if m == n + count && (x - edge).abs() < 3.0 => count += 1,
                // A long step may continue on the next line.
                None if lines[row[0]].x0 > edge + scan.size && !row.iter().any(|i| scan.barrier(*i)) => {}
                _ => break,
            }
            members.extend(row);
            y = here;
            end += 1;
        }
        // A table can also start with a column of numbers, but its cells stand further apart.
        if count >= 3 {
            members.iter().for_each(|i| code[*i] = true);
        }
        at = end;
    }
}

/// Small type below the running text that starts with a marker used above it.
fn footnotes(scan: &PageScan<'_>, notes: &mut HashMap<usize, String>) {
    let lines = scan.lines;
    let lowest = scan.free().filter(|i| scan.body[*i]).map(|i| lines[i].y).fold(0.0, f64::max);
    if lowest <= 0.0 {
        return;
    }
    let mut markers: HashSet<String> = HashSet::new();
    for i in scan.free().filter(|i| half(lines[*i].size) + 2 > scan.metrics.body) {
        markers.extend(references(&lines[i]).into_iter().map(|r| r.2));
    }
    for i in scan.free() {
        let line = &lines[i];
        if half(line.size) + 2 > scan.metrics.body || line.y < scan.page.height * 0.4 || line.region.is_some()
        {
            continue;
        }
        let text = line.text.trim_start();
        let marker: String = match text.chars().next() {
            Some(c) if c.is_ascii_digit() => text.chars().take_while(char::is_ascii_digit).take(3).collect(),
            Some(c) if "*†‡§¶".contains(c) => c.to_string(),
            _ => continue,
        };
        let below_text = scan
            .free()
            .filter(|j| scan.body[*j])
            .all(|j| lines[j].y < line.y || lines[j].x0 > line.x1 || lines[j].x1 < line.x0);
        if below_text && markers.contains(&marker) {
            notes.insert(i, marker);
        }
    }
}

/// Raised markers after a word, as (first glyph, end glyph, marker). Exponents follow a symbol.
pub(crate) fn references(line: &Line) -> Vec<(usize, usize, String)> {
    let mut out = vec![];
    let mut i = 0;
    while i < line.glyphs.len() {
        if line.glyphs[i].style.script != 1 {
            // Asterisks and daggers are raised by design.
            i += 1;
            continue;
        }
        let start = i;
        while i < line.glyphs.len() && line.glyphs[i].style.script == 1 {
            i += 1;
        }
        let end = line.glyphs.get(i).map_or(line.text.len(), |g| g.start);
        let marker = line.text[line.glyphs[start].start..end].trim();
        let known = (marker.len() <= 3 && !marker.is_empty() && marker.bytes().all(|b| b.is_ascii_digit()))
            || (marker.chars().count() == 1 && marker.starts_with(['*', '†', '‡', '§', '¶']));
        let before = line.text[..line.glyphs[start].start].trim_end();
        // After a word or the end of a sentence it is a note; after a symbol it is an exponent.
        let trimmed = before.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', '”', '’', '"']);
        let letters = trimmed.chars().rev().take_while(|c| c.is_alphabetic()).count();
        let sentence = trimmed.len() < before.len() && (trimmed.contains(' ') || trimmed.len() >= 8);
        let word = letters >= 2 || sentence;
        let plain = start > 0 && (sentence || !line.glyphs[start - 1].style.math);
        if known && word && plain {
            out.push((start, i, marker.to_owned()));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::label;

    #[test]
    fn caption_labels() {
        let read = |s: &str| label(s).map(|l| (l.0, l.1));
        assert_eq!(read("Figure 3.1  Graphic examples"), Some(("figure", "3.1".into())));
        assert_eq!(read("Fig. 2: A plot"), Some(("figure", "2".into())));
        assert_eq!(read("Table A-4. Terms"), Some(("table", "A-4".into())));
        assert_eq!(read("Figure 7–2"), Some(("figure", "7-2".into())));
        assert_eq!(read("TABLE II"), Some(("table", "II".into())));
        for text in ["Figure out why", "Tables 3", "Figures 1", "Figure", "Tableau 3"] {
            assert_eq!(read(text), None, "{text}");
        }
    }
}
