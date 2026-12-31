//! Writes a display formula as one line of text for search and screen readers. A PDF only says where
//! each sign stands, so brackets, rows, fractions, roots and limits are worked out from positions.
//! The picture of the formula stays what people see.

use crate::pdf_text::Line;

/// A sign, or a finished part of the formula with its text.
#[derive(Debug, Clone)]
pub(crate) struct Atom {
    pub text: String,
    pub x0: f64,
    pub x1: f64,
    /// Baseline.
    pub y: f64,
    pub size: f64,
    pub top: f64,
    pub bottom: f64,
}

/// A drawn horizontal line: left, right and height on the page.
pub(crate) type Rule = (f64, f64, f64);

impl Atom {
    fn height(&self) -> f64 {
        self.bottom - self.top
    }
    fn middle(&self) -> f64 {
        (self.x0 + self.x1) / 2.0
    }
    fn center(&self) -> f64 {
        (self.top + self.bottom) / 2.0
    }
    fn is(&self, signs: &str) -> bool {
        let mut chars = self.text.chars();
        matches!((chars.next(), chars.next()), (Some(c), None) if signs.contains(c))
    }
}

const LARGE: &str = "∑∏∐∫∬∭∮⋃⋂⋁⋀⨁⨂";
const DOTS: &str = ".·⋅";
const OPEN: &str = "([{⟨";
const CLOSE: &str = ")]}⟩";

pub(crate) fn atoms<'a>(lines: impl Iterator<Item = &'a Line>) -> Vec<Atom> {
    let mut out = vec![];
    for line in lines {
        for (i, g) in line.glyphs.iter().enumerate() {
            let end = line.glyphs.get(i + 1).map_or(line.text.len(), |n| n.start);
            let text = line.text[g.start..end].trim();
            if !text.is_empty() {
                let size = f64::from(g.size);
                out.push(Atom {
                    text: text.into(),
                    x0: g.x,
                    x1: g.x + f64::from(g.width) / 1000.0 * size,
                    y: f64::from(g.y),
                    size,
                    top: f64::from(g.top),
                    bottom: f64::from(g.bottom),
                });
            }
        }
    }
    out
}

/// The formula as text, or nothing if a letter or digit would be lost.
pub(crate) fn read(atoms: Vec<Atom>, rules: &[Rule]) -> Option<String> {
    let before = letters(atoms.iter().map(|a| a.text.as_str()));
    let mut atoms = brackets_in_pieces(dots(atoms));
    let number = take_number(&mut atoms);
    limits(&mut atoms, rules);

    // Inner parts are narrower than what holds them, so they are finished first.
    let mut parts: Vec<(f64, Part)> = rules.iter().map(|r| (r.1 - r.0, Part::Rule(*r))).collect();
    parts
        .extend(pairs(&atoms).into_iter().map(|(open, close)| (close.x1 - open.x0, Part::Pair(open, close))));
    parts.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (_, part) in parts {
        match part {
            Part::Rule(rule) => under_or_over(&mut atoms, rule),
            Part::Pair(open, close) => enclose(&mut atoms, &open, Some(&close)),
        }
    }
    let braces: Vec<Atom> =
        atoms.iter().filter(|a| a.is("{") && a.height() > a.size * 1.5).cloned().collect();
    braces.iter().rev().for_each(|open| enclose(&mut atoms, open, None));

    let mut text = table(atoms, false);
    if let Some(number) = number {
        text = format!("{text} {number}");
    }
    let text = text.replace(" ,", ",").replace(" .", ".");
    let text = text.trim().to_owned();
    (letters([text.as_str()].into_iter()) == before).then_some(text)
}

enum Part {
    Rule(Rule),
    Pair(Atom, Atom),
}

fn letters<'a>(texts: impl Iterator<Item = &'a str>) -> Vec<char> {
    let mut out: Vec<char> = texts
        .flat_map(str::chars)
        .filter(|c| c.is_alphanumeric() && accent(c.encode_utf8(&mut [0; 4])).is_none())
        .collect();
    out.sort_unstable();
    out
}

/// Takes the atoms that pass `test` out of the list.
fn take(atoms: &mut Vec<Atom>, test: impl Fn(&Atom) -> bool) -> Vec<Atom> {
    let (out, rest) = std::mem::take(atoms).into_iter().partition(test);
    *atoms = rest;
    out
}

/// A finished part, level with the signs beside it.
fn whole(text: String, inside: &[Atom], area: (f64, f64, f64, f64), axis: f64) -> Atom {
    let size = inside.iter().map(|a| a.size).fold(0.0, f64::max);
    Atom { text, x0: area.0, top: area.1, x1: area.2, bottom: area.3, y: axis + size * 0.25, size }
}

fn extent(atoms: &[Atom]) -> (f64, f64, f64, f64) {
    atoms.iter().fold((f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY), |e, a| {
        (e.0.min(a.x0), e.1.min(a.top), e.2.max(a.x1), e.3.max(a.bottom))
    })
}

/// Three dots in a row, a column or a slope are one sign.
fn dots(mut atoms: Vec<Atom>) -> Vec<Atom> {
    let mut points = take(&mut atoms, |a| a.is(DOTS));
    points.sort_by(|a, b| a.x0.total_cmp(&b.x0).then(a.y.total_cmp(&b.y)));
    while !points.is_empty() {
        let mut run = vec![points.remove(0)];
        while run.len() < 3 {
            let last = &run[run.len() - 1];
            let step = |p: &Atom| (p.x0 - last.x0, p.y - last.y);
            let next = points.iter().position(|p| {
                let (dx, dy) = step(p);
                let first = &run[0];
                let same = run.len() == 1
                    || ((dx - (last.x0 - first.x0)).abs() < p.size * 0.12
                        && (dy - (last.y - first.y)).abs() < p.size * 0.12);
                let far = dx.hypot(dy);
                p.text == last.text && same && far > p.size * 0.1 && far < p.size * 0.75
            });
            let Some(next) = next else { break };
            run.push(points.remove(next));
        }
        if run.len() < 3 {
            // Only the first is used up; the others may belong to another run.
            points.extend(run.drain(1..));
            points.sort_by(|a, b| a.x0.total_cmp(&b.x0).then(a.y.total_cmp(&b.y)));
            atoms.append(&mut run);
            continue;
        }
        let (dx, dy) = (run[2].x0 - run[0].x0, run[2].y - run[0].y);
        let size = run[0].size;
        let sign = if dy.abs() < size * 0.2 {
            "…"
        } else if dx < size * 0.2 {
            "⋮"
        } else {
            "⋱"
        };
        let area = extent(&run);
        let mut one = whole(sign.into(), &run, area, (area.1 + area.3) / 2.0);
        if sign == "…" {
            one.y = run[0].y;
        }
        atoms.push(one);
    }
    atoms
}

/// Which bracket a piece of a tall bracket belongs to.
fn piece(text: &str) -> Option<&'static str> {
    let mut chars = text.chars();
    let (Some(c), None) = (chars.next(), chars.next()) else { return None };
    Some(match c {
        '\u{f8eb}'..='\u{f8ed}' | '⎛'..='⎝' => "(",
        '\u{f8f6}'..='\u{f8f8}' | '⎞'..='⎠' => ")",
        '\u{f8ee}'..='\u{f8f0}' | '⎡'..='⎣' => "[",
        '\u{f8f9}'..='\u{f8fb}' | '⎤'..='⎦' => "]",
        '\u{f8f1}'..='\u{f8f4}' | '⎧'..='⎪' => "{",
        '\u{f8fc}'..='\u{f8fe}' | '⎫'..='⎭' => "}",
        _ => return None,
    })
}

fn brackets_in_pieces(mut atoms: Vec<Atom>) -> Vec<Atom> {
    let mut pieces = take(&mut atoms, |a| piece(&a.text).is_some());
    pieces.sort_by(|a, b| a.top.total_cmp(&b.top));
    let mut made: Vec<Atom> = vec![];
    for mut p in pieces {
        let sign = piece(&p.text).unwrap_or_default();
        let above = made.iter_mut().find(|m| {
            // The straight piece of a brace is the same sign on both sides.
            let same = m.text == sign || (p.is("⎪\u{f8f4}") && m.is("{}"));
            same && (m.middle() - p.middle()).abs() < p.size * 0.5 && p.top - m.bottom < p.size * 0.5
        });
        match above {
            Some(m) => m.bottom = m.bottom.max(p.bottom),
            None => {
                p.text = sign.into();
                made.push(p);
            }
        }
    }
    for m in &mut made {
        m.y = m.center() + m.size * 0.25;
    }
    atoms.append(&mut made);
    atoms
}

/// "(3.12)" far to the right names the formula and is said last.
fn take_number(atoms: &mut Vec<Atom>) -> Option<String> {
    let size = atoms.iter().map(|a| a.size).fold(0.0, f64::max);
    let mut order: Vec<&Atom> = atoms.iter().collect();
    order.sort_by(|a, b| b.x0.total_cmp(&a.x0));
    let last = *order.first()?;
    if !last.text.ends_with(')') || last.height() > size * 1.6 {
        return None;
    }
    let mut from = last.x0;
    let mut text = String::new();
    for a in order {
        if from - a.x1 > size * 1.5 {
            break;
        }
        if (a.y - last.y).abs() > size * 0.2 {
            return None;
        }
        text.insert_str(0, &a.text);
        from = a.x0;
    }
    let inner = text.strip_prefix('(')?.strip_suffix(')')?;
    let plain = inner.chars().all(|c| c.is_ascii_alphanumeric() || ".-–*'".contains(c));
    let alone = atoms.iter().any(|a| a.x0 < from);
    if !(plain && alone && inner.len() <= 10 && inner.contains(|c: char| c.is_ascii_digit())) {
        return None;
    }
    take(atoms, |a| a.x0 >= from);
    Some(text)
}

/// Puts what stands above, below and at the corners of a sum or integral behind it.
fn limits(atoms: &mut Vec<Atom>, rules: &[Rule]) {
    let signs: Vec<Atom> = take(atoms, |a| a.is(LARGE));
    for mut sign in signs {
        let size = sign.size;
        let mut found = [vec![], vec![]];
        for (side, list) in found.iter_mut().enumerate() {
            let level = |a: &Atom| {
                let near = if side == 0 { a.top - sign.bottom } else { sign.top - a.bottom };
                let outer = if side == 0 { a.center() > sign.center() } else { a.center() < sign.center() };
                (near < size * 0.7, near > -size * 0.8, outer)
            };
            // The signs of one limit touch; what follows the sum stands apart or is larger.
            let mut small: Vec<usize> = (0..atoms.len())
                .filter(|i| {
                    let a = &atoms[*i];
                    let (close, beyond, outer) = level(a);
                    // The bar of a fraction keeps the sums above and below it apart.
                    let (low, high) = (a.center().min(sign.center()), a.center().max(sign.center()));
                    let barred = rules
                        .iter()
                        .any(|r| r.0 < sign.middle() && r.1 > sign.middle() && r.2 > low && r.2 < high);
                    !barred && a.size < size * 0.86 && close && beyond && outer
                })
                .collect();
            small.sort_by(|a, b| atoms[*a].x0.total_cmp(&atoms[*b].x0));
            let mut run: Vec<usize> = vec![];
            for i in small {
                let gap = run.last().map(|l| atoms[i].x0 - atoms[*l].x1);
                if gap.is_some_and(|g| g > size * 0.4) {
                    if reaches(&run, atoms, &sign) {
                        break;
                    }
                    run.clear();
                }
                run.push(i);
            }
            if reaches(&run, atoms, &sign) {
                run.sort_unstable_by(|a, b| b.cmp(a));
                *list = run.into_iter().map(|i| atoms.remove(i)).collect();
            }
        }
        for (list, mark) in found.into_iter().zip(['_', '^']) {
            if !list.is_empty() {
                sign.x1 = sign.x1.max(extent(&list).2.min(sign.x1 + size * 1.2));
                sign.text += &script(mark, table(list, false));
            }
        }
        sign.y = sign.center() + size * 0.25;
        atoms.push(sign);
    }
}

fn reaches(run: &[usize], atoms: &[Atom], sign: &Atom) -> bool {
    let (Some(first), Some(last)) = (run.first(), run.last()) else { return false };
    atoms[*first].x0 < sign.x1 + sign.size * 0.35 && atoms[*last].x1 > sign.x0
}

fn script(mark: char, text: String) -> String {
    let word = text.chars().all(|c| c.is_alphanumeric() || "*′'".contains(c));
    if word || text.chars().count() == 1 || enclosed(&text) {
        format!("{mark}{text}")
    } else {
        format!("{mark}({text})")
    }
}

/// Where the bracket that opens the text closes again.
fn closing(text: &str) -> Option<usize> {
    let mut depth = 0;
    for (i, c) in text.char_indices() {
        depth += i32::from(c == '(') - i32::from(c == ')');
        if depth == 0 {
            return Some(i + c.len_utf8());
        }
    }
    None
}

fn enclosed(text: &str) -> bool {
    text.starts_with('(') && closing(text) == Some(text.len())
}

/// Puts brackets around a part unless it is a single term: a number, a word, or a sign with its scripts.
fn term(text: String) -> String {
    let number = text.chars().all(|c| c.is_ascii_digit() || c == '.');
    let word = text.chars().all(char::is_alphabetic);
    let mut rest = text.trim_start_matches('√');
    if rest.starts_with('(') {
        rest = &rest[closing(rest).unwrap_or(0)..];
    } else {
        let mut chars = rest.chars();
        chars.next();
        rest = chars.as_str();
    }
    rest = rest.trim_start_matches(|c| ('\u{300}'..='\u{36f}').contains(&c) || c == '!');
    while let Some(script) = rest.strip_prefix(['_', '^']) {
        let end = if script.starts_with('(') {
            closing(script).unwrap_or(script.len())
        } else {
            script.find(|c: char| !c.is_alphanumeric()).unwrap_or(script.len()).max(1)
        };
        rest = script.get(end..).unwrap_or_default();
    }
    if number || word || rest.is_empty() { text } else { format!("({text})") }
}

/// A drawn line is the bar of a fraction or the roof of a root.
fn under_or_over(atoms: &mut Vec<Atom>, (left, right, y): Rule) {
    let size = atoms.iter().map(|a| a.size).fold(0.0, f64::max);
    let root = atoms.iter().position(|a| {
        a.is("√") && (a.x1 - left).abs() < size * 0.35 && (a.top - y).abs() < size * 0.45 && a.bottom > y
    });
    let within = |a: &Atom| a.middle() > left - size * 0.1 && a.middle() < right + size * 0.1;
    if let Some(root) = root {
        let root = atoms.remove(root);
        let inside = take(atoms, |a| within(a) && a.center() > y && a.center() < root.bottom + size * 0.2);
        let area = extent(&inside);
        let base = inside.iter().max_by(|a, b| a.size.total_cmp(&b.size)).map_or(root.bottom, |a| a.y);
        let text = format!("√{}", term(table(inside.clone(), false)));
        let mut one = whole(text, &inside, (root.x0, y, right, root.bottom.max(area.3)), 0.0);
        (one.y, one.size) = (base, if one.size > 0.0 { one.size } else { root.size });
        atoms.push(one);
        return;
    }
    // Both halves grow away from the bar as long as nothing interrupts them.
    let half = |up: bool| {
        let mut picked: Vec<usize> = vec![];
        let mut edge = y;
        loop {
            // Another row stands further off than the raised and lowered parts of this one.
            let room = if picked.is_empty() { 0.5 } else { 0.12 };
            let gap = |i: &usize| if up { edge - atoms[*i].bottom } else { atoms[*i].top - edge };
            let next = (0..atoms.len())
                .filter(|i| {
                    let a = &atoms[*i];
                    let side = if up { a.center() < y } else { a.center() > y };
                    let main = picked.iter().map(|p| &atoms[*p]).max_by(|a, b| a.size.total_cmp(&b.size));
                    let row = main.is_none_or(|m| {
                        a.size < m.size * 0.86 || (a.y - m.y).abs() < a.size.max(m.size) * 0.7
                    });
                    !picked.contains(i) && within(a) && side && row && gap(i) < a.size * room
                })
                .min_by(|a, b| gap(a).total_cmp(&gap(b)));
            let Some(next) = next else { return picked };
            edge = if up { edge.min(atoms[next].top) } else { edge.max(atoms[next].bottom) };
            picked.push(next);
        }
    };
    let (over, under) = (half(true), half(false));
    if over.is_empty() || under.is_empty() {
        return;
    }
    let pick = |list: &[usize]| list.iter().map(|i| atoms[*i].clone()).collect::<Vec<_>>();
    let (over_atoms, under_atoms) = (pick(&over), pick(&under));
    let all: Vec<Atom> = over_atoms.iter().chain(&under_atoms).cloned().collect();
    let text = format!("{}/{}", term(table(over_atoms, false)), term(table(under_atoms, false)));
    let area = extent(&all);
    let mut one = whole(text, &all, (left.min(area.0), area.1, right.max(area.2), area.3), y);
    // A fraction in a sentence or a matrix is set smaller, but stands level with full-size signs.
    if one.size > size * 0.6 {
        one.size = size;
        one.y = y + size * 0.25;
    }
    let mut index = 0;
    atoms.retain(|_| {
        index += 1;
        !over.contains(&(index - 1)) && !under.contains(&(index - 1))
    });
    atoms.push(one);
}

/// Tall brackets that belong together.
fn pairs(atoms: &[Atom]) -> Vec<(Atom, Atom)> {
    let tall = |a: &&Atom| a.height() > a.size * 1.12;
    let mut order: Vec<&Atom> = atoms.iter().filter(tall).filter(|a| a.is(OPEN) || a.is(CLOSE)).collect();
    order.sort_by(|a, b| a.x0.total_cmp(&b.x0));
    let (mut waiting, mut out): (Vec<&Atom>, _) = (vec![], vec![]);
    for a in order {
        if a.is(OPEN) {
            waiting.push(a);
        } else if let Some(at) = waiting.iter().rposition(|o| {
            let slack = o.height() * 0.25;
            (o.top - a.top).abs() < slack && (o.bottom - a.bottom).abs() < slack
        }) {
            out.push((waiting.remove(at).clone(), a.clone()));
        }
    }
    out
}

/// Turns a bracket and what it holds into one part. A brace without a partner holds the cases beside it.
fn enclose(atoms: &mut Vec<Atom>, open: &Atom, close: Option<&Atom>) {
    let here = |a: &Atom, b: &Atom| a.text == b.text && a.x0 == b.x0 && a.top == b.top;
    let (left, right) = (open.x1.min(open.x0 + open.size), close.map_or(f64::INFINITY, |c| c.x0));
    let slack = open.size * 0.3;
    let level = |a: &Atom| a.center() > open.top - slack && a.center() < open.bottom + slack;
    if !atoms.iter().any(|a| here(a, open)) {
        return;
    }
    let inside = take(atoms, |a| {
        !here(a, open)
            && a.middle() > left - slack
            && a.middle() < right
            && level(a)
            && !close.is_some_and(|c| here(a, c))
    });
    take(atoms, |a| here(a, open) || close.is_some_and(|c| here(a, c)));
    let area = extent(&inside);
    let text =
        format!("{}{}{}", open.text, table(inside.clone(), true), close.map_or("}", |c| c.text.as_str()));
    let end = close.map_or(area.2, |c| c.x1);
    let mut one = whole(text, &inside, (open.x0, open.top, end, open.bottom), open.center());
    if one.size == 0.0 {
        one.size = open.size;
    }
    atoms.push(one);
}

/// Rows from top to bottom, separated by semicolons. `cells` also marks the columns.
fn table(atoms: Vec<Atom>, cells: bool) -> String {
    let size = atoms.iter().map(|a| a.size).fold(0.0, f64::max);
    let (mut main, small): (Vec<Atom>, Vec<Atom>) = atoms.into_iter().partition(|a| a.size > size * 0.86);
    main.sort_by(|a, b| a.y.total_cmp(&b.y));
    let mut rows: Vec<(f64, Vec<Atom>)> = vec![];
    for a in main {
        match rows.last_mut() {
            Some((y, row)) if a.y - *y < size * 0.6 => row.push(a),
            _ => rows.push((a.y, vec![a])),
        }
    }
    for a in small {
        let far = |y: f64| (a.y - y + size * 0.1).abs();
        if let Some((_, row)) = rows.iter_mut().min_by(|p, q| far(p.0).total_cmp(&far(q.0))) {
            row.push(a);
        }
    }
    rows.into_iter().map(|(_, row)| one_row(row, size, cells)).collect::<Vec<_>>().join("; ")
}

fn accent(text: &str) -> Option<char> {
    Some(match text {
        "ˆ" | "^" => '\u{302}',
        "˜" => '\u{303}',
        "¯" => '\u{304}',
        "˙" => '\u{307}',
        "¨" => '\u{308}',
        "⃗" => '\u{20d7}',
        _ => return None,
    })
}

fn one_row(row: Vec<Atom>, size: f64, cells: bool) -> String {
    let (mut main, mut small): (Vec<Atom>, Vec<Atom>) = row.into_iter().partition(|a| a.size > size * 0.86);
    main.sort_by(|a, b| a.x0.total_cmp(&b.x0));
    // Hats and bars are signs of their own, drawn over a letter.
    let mut i = 0;
    while i < main.len() {
        let at = main[i].middle();
        let under = |j: &usize| *j != i && main[*j].x0 - size * 0.15 < at && main[*j].x1 + size * 0.15 > at;
        let near = |j: &usize| (main[*j].middle() - at).abs();
        let base = (0..main.len()).filter(under).min_by(|a, b| near(a).total_cmp(&near(b)));
        if let (Some(mark), Some(base)) = (accent(&main[i].text), base) {
            main[base].text.push(mark);
            main.remove(i);
        } else {
            i += 1;
        }
    }
    let mut heights: Vec<f64> = main.iter().map(|a| a.y).collect();
    heights.sort_by(f64::total_cmp);
    let line = heights.get(heights.len() / 2).copied().unwrap_or(0.0);
    // Words such as "lim" and "max" have their condition below them; it is said after the word.
    small.sort_by(|a, b| a.x0.total_cmp(&b.x0));
    let mut start = 0;
    while start < small.len() {
        let mut end = start + 1;
        while end < small.len()
            && small[end].x0 - small[end - 1].x1 < size * 0.4
            && (small[end].y - small[start].y).abs() < size * 0.3
        {
            end += 1;
        }
        let (from, to) = (small[start].x0, small[end - 1].x1);
        let beneath = small[start..end].iter().all(|a| a.top > line);
        if beneath && let Some(first) = main.iter().position(|a| a.x1 > from + size * 0.1 && a.middle() < to)
        {
            let mut last = first;
            while main.get(last + 1).is_some_and(|n| n.x0 - main[last].x1 < size * 0.11) {
                last += 1;
            }
            if main[last].x1 - from > size * 0.3 {
                let below: Vec<Atom> = small.drain(start..end).collect();
                main[last].text += &script('_', table(below, false));
                continue;
            }
        }
        start = end;
    }
    let mut all: Vec<(bool, Atom)> =
        main.into_iter().map(|a| (true, a)).chain(small.into_iter().map(|a| (false, a))).collect();
    all.sort_by(|a, b| a.1.x0.total_cmp(&b.1.x0));

    let mut out = String::new();
    let mut end: Option<f64> = None;
    let mut at = 0;
    while at < all.len() {
        let (is_main, a) = &all[at];
        if let Some(end) = end {
            let gap = a.x0 - end;
            if cells && gap > size * 0.75 && !out.ends_with(',') {
                out.push(',');
            }
            if (gap > size * 0.11 && *is_main) || out.ends_with(',') {
                out.push(' ');
            }
        }
        if *is_main {
            // "x_1 y" and not "x_1y", which would say that both are lowered.
            let lowered = out.rsplit(' ').next().is_some_and(|w| {
                w.rsplit(['_', '^'])
                    .next()
                    .is_some_and(|t| t.len() < w.len() && t.chars().all(char::is_alphanumeric))
            });
            if lowered && a.text.starts_with(char::is_alphanumeric) {
                out.push(' ');
            }
            out.push_str(&a.text);
            end = Some(a.x1);
            at += 1;
            continue;
        }
        // Everything small up to the next full-size sign, lowered and raised parts apart.
        let mut last = at + 1;
        while last < all.len() && !all[last].0 && all[last].1.x0 - all[last - 1].1.x1 < size * 0.6 {
            last += 1;
        }
        let parts: Vec<Atom> = all[at..last].iter().map(|(_, a)| a.clone()).collect();
        end = Some(extent(&parts).2);
        let (up, down): (Vec<Atom>, Vec<Atom>) =
            parts.into_iter().partition(|a| a.center() < line - size * 0.27);
        for (list, mark) in [(down, '_'), (up, '^')] {
            if !list.is_empty() && out.is_empty() {
                // Nothing stands before them, so they are not a script of anything.
                out.push_str(&table(list, false));
                out.push(' ');
            } else if !list.is_empty() {
                out.push_str(&script(mark, table(list, false)));
            }
        }
        at = last;
    }
    out
}
