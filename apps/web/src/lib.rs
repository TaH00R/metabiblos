//! The converter for a web page. Runs in a Web Worker, which the page can stop at any time.
//! Nothing here can reach the network.

use std::{collections::HashMap, io, time::Duration};

use js_sys::Function;
use metabiblos_model::Book;
use metabiblos_parsers::{Limits, ParseRequest, parse};
use metabiblos_renderer::{Format, Theme, export, file_name, preview_html, preview_style, theme, themes};
use wasm_bindgen::prelude::*;

/// Errors reach the page as `{code, message}` in JSON.
fn fail(code: &str, message: &str) -> JsValue {
    JsValue::from_str(&serde_json::json!({"code": code, "message": message}).to_string())
}

fn find(id: &str) -> Result<Theme, JsValue> {
    theme(id).ok_or_else(|| fail("UNKNOWN_THEME", "There is no such theme."))
}

fn format(name: &str) -> Format {
    if name == "site" { Format::Site } else { Format::Html }
}

/// `[{id, name}]` in JSON.
#[wasm_bindgen]
pub fn theme_list() -> String {
    let list: Vec<_> = themes().iter().map(|t| serde_json::json!({"id": t.id, "name": t.name})).collect();
    serde_json::json!(list).to_string()
}

/// A converted book with its pictures.
#[wasm_bindgen]
pub struct Converted {
    book: Book,
    pictures: HashMap<String, Vec<u8>>,
}

#[wasm_bindgen]
impl Converted {
    /// `progress` is called with the phase and a fraction from 0 to 1.
    #[wasm_bindgen(constructor)]
    pub fn new(bytes: &[u8], filename: &str, progress: &Function) -> Result<Converted, JsValue> {
        let limits = Limits { input_bytes: 200 << 20, time: Duration::from_secs(300), ..Limits::default() };
        let request = ParseRequest { bytes, filename, limits, resolver: None };
        let mut tell = |phase: &str, fraction: f32| {
            let _ = progress.call2(&JsValue::NULL, &phase.into(), &fraction.into());
        };
        let out = parse(&request, &mut tell).map_err(|e| fail(e.code, &e.message))?;
        let pictures = out.assets.into_iter().map(|(asset, bytes)| (asset.id, bytes)).collect();
        Ok(Self { book: out.book, pictures })
    }

    /// The document model in JSON.
    pub fn document(&self) -> Result<String, JsValue> {
        serde_json::to_string(&self.book).map_err(|e| fail("RENDER_FAILED", &e.to_string()))
    }

    /// Title, number of chapters and what to check, in JSON.
    pub fn summary(&self) -> String {
        serde_json::json!({
            "title": self.book.metadata.title,
            "chapters": self.book.chapters.len(),
            "pictures": self.pictures.len(),
            "diagnostics": self.book.diagnostics,
        })
        .to_string()
    }

    /// The page for reading. It asks for its pictures by message.
    pub fn page(&self, theme: &str) -> Result<String, JsValue> {
        preview_html(&self.book, &find(theme)?).map_err(|e| fail("RENDER_FAILED", &e.to_string()))
    }

    pub fn picture(&self, id: &str) -> Option<Vec<u8>> {
        self.pictures.get(id).cloned()
    }

    pub fn picture_type(&self, id: &str) -> Option<String> {
        self.book.assets.iter().find(|a| a.id == id).map(|a| a.mime.clone())
    }

    /// `format` is "html" for a single file or "site" for a ZIP file.
    pub fn download(&self, theme: &str, format_name: &str) -> Result<Vec<u8>, JsValue> {
        let read = |asset: &metabiblos_model::Asset| {
            self.pictures.get(&asset.id).cloned().ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))
        };
        export(&self.book, &find(theme)?, format(format_name), &read)
            .map_err(|e| fail("RENDER_FAILED", &e.to_string()))
    }

    pub fn file_name(&self, format_name: &str) -> String {
        file_name(&self.book, format(format_name))
    }
}

/// Stylesheet and body class for a book page that is already open, in JSON.
#[wasm_bindgen]
pub fn page_style(theme: &str) -> Result<String, JsValue> {
    let (css, body_class) =
        preview_style(&find(theme)?).map_err(|e| fail("RENDER_FAILED", &e.to_string()))?;
    Ok(serde_json::json!({"css": css, "bodyClass": body_class}).to_string())
}
