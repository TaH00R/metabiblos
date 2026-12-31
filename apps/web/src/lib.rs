//! The converter for a web page. Runs in a Web Worker, which the page can stop at any time.
//! Nothing here can reach the network, and nothing is remembered between calls: the page keeps the
//! open books and passes them in as JSON.

use std::{collections::HashMap, io, time::Duration};

use js_sys::{Function, Uint8Array};
use metabiblos_model::{Asset, Book, validate};
use metabiblos_parsers::{Limits, ParseRequest, parse};
use metabiblos_renderer::{
    Format, RenderError, Theme, export, file_name, preview_html, preview_style, theme, themes,
};
use serde::de::DeserializeOwned;
use wasm_bindgen::prelude::*;

/// The largest file taken, in bytes. The page shows the same number.
const INPUT: u64 = 200 << 20;

/// Errors reach the page as `{code, message}` in JSON.
fn fail(code: &str, message: &str) -> JsValue {
    JsValue::from_str(&serde_json::json!({"code": code, "message": message}).to_string())
}

fn refused(e: RenderError) -> JsValue {
    fail(e.code(), &e.to_string())
}

fn read<T: DeserializeOwned>(json: &str) -> Result<T, JsValue> {
    serde_json::from_str(json)
        .map_err(|e| fail("INVALID_BODY", &format!("The request could not be read: {e}")))
}

fn format(name: &str) -> Format {
    if name == "site" { Format::Site } else { Format::Html }
}

/// The built-in themes, the default one first in its own field.
#[wasm_bindgen]
pub fn theme_list() -> String {
    serde_json::json!({"default": theme("paper"), "themes": themes()}).to_string()
}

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
        let limits = Limits { input_bytes: INPUT, time: Duration::from_secs(300), ..Limits::default() };
        let request = ParseRequest { bytes, filename, limits, resolver: None };
        let mut tell = |phase: &str, fraction: f32| {
            let _ = progress.call2(&JsValue::NULL, &phase.into(), &fraction.into());
        };
        let out = parse(&request, &mut tell).map_err(|e| fail(e.code, &e.message))?;
        let pictures = out.assets.into_iter().map(|(asset, bytes)| (asset.id, bytes)).collect();
        Ok(Self { book: out.book, pictures })
    }

    pub fn document(&self) -> Result<String, JsValue> {
        serde_json::to_string(&self.book).map_err(|e| fail("INTERNAL", &e.to_string()))
    }

    /// Hands over the bytes of a picture.
    pub fn take_picture(&mut self, id: &str) -> Option<Vec<u8>> {
        self.pictures.remove(id)
    }
}

/// Refuses an edited document that breaks the rules of the document model.
#[wasm_bindgen]
pub fn check_document(document: &str) -> Result<(), JsValue> {
    let book: Book = read(document)?;
    match validate(&book).into_iter().next() {
        Some(issue) => Err(fail("INVALID_MODEL", &format!("The document is not valid: {issue}"))),
        None => Ok(()),
    }
}

#[wasm_bindgen]
pub fn check_theme(theme: &str) -> Result<(), JsValue> {
    read::<Theme>(theme)?.validate().map_err(refused)
}

/// The page for reading. It asks for its pictures by message.
#[wasm_bindgen]
pub fn page(document: &str, theme: &str) -> Result<String, JsValue> {
    preview_html(&read::<Book>(document)?, &read(theme)?).map_err(refused)
}

/// Stylesheet and body class for a book page that is already open, in JSON.
#[wasm_bindgen]
pub fn page_style(theme: &str) -> Result<String, JsValue> {
    let (css, body_class) = preview_style(&read(theme)?).map_err(refused)?;
    Ok(serde_json::json!({"css": css, "bodyClass": body_class}).to_string())
}

#[wasm_bindgen]
pub struct Download {
    name: String,
    bytes: Vec<u8>,
}

#[wasm_bindgen]
impl Download {
    /// `format_name` is "html" for a single file or "site" for a ZIP file. `picture` returns the
    /// bytes of the picture with the given ID.
    #[wasm_bindgen(constructor)]
    pub fn new(
        document: &str,
        theme: &str,
        format_name: &str,
        picture: &Function,
    ) -> Result<Download, JsValue> {
        let book: Book = read(document)?;
        let load = |asset: &Asset| {
            let found = picture.call1(&JsValue::NULL, &asset.id.as_str().into()).ok();
            let bytes = found.and_then(|v| v.dyn_into::<Uint8Array>().ok());
            bytes.map(|b| b.to_vec()).ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))
        };
        let format = format(format_name);
        let bytes = export(&book, &read(theme)?, format, &load).map_err(refused)?;
        Ok(Self { name: file_name(&book, format), bytes })
    }

    pub fn name(&self) -> String {
        self.name.clone()
    }

    pub fn take_bytes(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.bytes)
    }
}
