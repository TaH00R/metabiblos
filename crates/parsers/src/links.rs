use metabiblos_model::*;

/// Marks an href that still needs resolving. NUL cannot occur in parsed source attributes.
pub(crate) const RAW: &str = "\0";

pub(crate) enum Target {
    Href(String),
    Footnote(String),
    /// Unresolvable or unsafe: keep the text, drop the link.
    Drop,
}

/// Resolves every pending link in place. Returns how many links were dropped.
pub(crate) fn resolve(chapters: &mut [Chapter], lookup: &dyn Fn(&str) -> Target) -> usize {
    let mut dropped = 0;
    for chapter in chapters {
        walk_blocks_mut(&mut chapter.blocks, &mut |block| {
            for group in block.inline_groups_mut() {
                resolve_run(group, lookup, &mut dropped);
            }
        });
    }
    dropped
}

fn resolve_run(run: &mut Vec<Inline>, lookup: &dyn Fn(&str) -> Target, dropped: &mut usize) {
    let mut out = Vec::with_capacity(run.len());
    for mut inline in run.drain(..) {
        if let Some(children) = inline.children_mut() {
            resolve_run(children, lookup, dropped);
        }
        match inline {
            Inline::Link { href, children } if href.starts_with(RAW) => match lookup(&href[RAW.len()..]) {
                Target::Href(href) => out.push(Inline::Link { href, children }),
                Target::Footnote(target) => {
                    // A short marker such as "3" or "*" is the reference itself; longer text is prose.
                    if inline_text(&children).trim().chars().count() > 5 {
                        out.push(Inline::Link { href: format!("#{target}"), children });
                    } else {
                        out.push(Inline::FootnoteRef { target });
                    }
                }
                Target::Drop => {
                    *dropped += 1;
                    out.extend(children);
                }
            },
            // A superscript that only wrapped a footnote marker is redundant.
            Inline::Superscript { children }
                if children.len() == 1 && matches!(children[0], Inline::FootnoteRef { .. }) =>
            {
                out.extend(children)
            }
            other => out.push(other),
        }
    }
    // Unwrapped links leave neighboring text in pieces.
    for inline in out {
        match (run.last_mut(), inline) {
            (Some(Inline::Text { value }), Inline::Text { value: more }) => value.push_str(&more),
            (_, inline) => run.push(inline),
        }
    }
}

/// Collapses whitespace the way HTML does, trims the ends, and merges adjacent text.
pub(crate) fn tidy(run: Vec<Inline>) -> Vec<Inline> {
    let mut after_space = true;
    let mut out = collapse(run, &mut after_space);
    trim_end(&mut out);
    out
}

fn collapse(run: Vec<Inline>, after_space: &mut bool) -> Vec<Inline> {
    let mut out: Vec<Inline> = Vec::with_capacity(run.len());
    for mut inline in run {
        match &mut inline {
            Inline::Text { value } => {
                let mut text = String::with_capacity(value.len());
                for c in value.chars() {
                    if matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0c') {
                        if !*after_space {
                            text.push(' ');
                        }
                        *after_space = true;
                    } else if !c.is_control() {
                        text.push(c);
                        *after_space = false;
                    }
                }
                if text.is_empty() {
                    continue;
                }
                if let Some(Inline::Text { value: previous }) = out.last_mut() {
                    previous.push_str(&text);
                    continue;
                }
                *value = text;
            }
            Inline::LineBreak => *after_space = true,
            Inline::Code { value } if value.is_empty() => continue,
            _ => match inline.children_mut() {
                Some(children) => {
                    *children = collapse(std::mem::take(children), after_space);
                    if children.is_empty() {
                        continue;
                    }
                }
                None => *after_space = false,
            },
        }
        out.push(inline);
    }
    out
}

fn trim_end(run: &mut Vec<Inline>) {
    while let Some(last) = run.last_mut() {
        match last {
            Inline::Text { value } => value.truncate(value.trim_end_matches(' ').len()),
            Inline::LineBreak => {
                run.pop();
                continue;
            }
            other => {
                if let Some(children) = other.children_mut() {
                    trim_end(children);
                }
            }
        }
        let empty = match run.last() {
            Some(Inline::Text { value }) => value.is_empty(),
            Some(i) => i.children().is_some_and(Vec::is_empty),
            None => false,
        };
        if !empty {
            break;
        }
        run.pop();
    }
}
