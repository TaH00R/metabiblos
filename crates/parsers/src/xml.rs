use quick_xml::events::Event;

use crate::ParseError;

/// Minimal XML tree for package metadata. DTDs are ignored and custom entities never expand, so
/// external entities and entity bombs have no effect.
#[derive(Debug, Default)]
pub(crate) struct Element {
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub text: String,
    pub children: Vec<Element>,
}

const MAX_DEPTH: usize = 64;

fn local(name: &str) -> String {
    name.rsplit(':').next().unwrap_or_default().to_owned()
}

pub(crate) fn parse(text: &str, what: &str) -> Result<Element, ParseError> {
    let bad =
        |detail: String| ParseError::new("MALFORMED_EPUB", format!("{what} is not valid XML: {detail}"));
    let mut reader = quick_xml::Reader::from_str(text);
    let mut stack = vec![Element::default()];
    loop {
        let event = reader.read_event().map_err(|e| bad(e.to_string()))?;
        match event {
            Event::Start(ref tag) | Event::Empty(ref tag) => {
                let mut element = Element { name: local(tag.name().as_ref()), ..Default::default() };
                for attr in tag.attributes().with_checks(false).flatten() {
                    let raw = attr.value.to_string();
                    let value = quick_xml::escape::unescape(&raw).map(|v| v.into_owned()).unwrap_or(raw);
                    element.attrs.push((local(attr.key.as_ref()), value));
                }
                if matches!(event, Event::Empty(_)) {
                    if let Some(parent) = stack.last_mut() {
                        parent.children.push(element);
                    }
                } else if stack.len() >= MAX_DEPTH {
                    return Err(bad("nested too deeply".into()));
                } else {
                    stack.push(element);
                }
            }
            Event::End(_) => {
                if stack.len() < 2 {
                    return Err(bad("unexpected closing tag".into()));
                }
                if let (Some(done), Some(parent)) = (stack.pop(), stack.last_mut()) {
                    parent.children.push(done);
                }
            }
            Event::Text(t) => {
                if let Some(top) = stack.last_mut() {
                    top.text.push_str(&t);
                }
            }
            Event::CData(t) => {
                if let Some(top) = stack.last_mut() {
                    top.text.push_str(&t);
                }
            }
            Event::GeneralRef(r) => {
                let entity = format!("&{};", &*r);
                if let (Some(top), Ok(value)) = (stack.last_mut(), quick_xml::escape::unescape(&entity)) {
                    top.text.push_str(&value);
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if stack.len() != 1 {
        return Err(bad("unclosed element".into()));
    }
    Ok(stack.pop().unwrap_or_default())
}

impl Element {
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }

    /// All descendants with this local name, in document order.
    pub fn find_all<'a>(&'a self, name: &str) -> Vec<&'a Element> {
        let mut out = vec![];
        for child in &self.children {
            if child.name == name {
                out.push(child);
            }
            out.extend(child.find_all(name));
        }
        out
    }

    pub fn find(&self, name: &str) -> Option<&Element> {
        self.find_all(name).into_iter().next()
    }

    pub fn trimmed(&self) -> String {
        self.text.split_whitespace().collect::<Vec<_>>().join(" ")
    }
}
