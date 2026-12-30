//! Tegas in the browser. `web/` is the only user. Everything runs on the device:
//! this crate reads no files and no network. The page gives the bytes, the time
//! and the random bytes. Answers are JSON text or bytes. An error is the JSON
//! `{"code": "S4014" or null, "message": "..."}`.

#![forbid(unsafe_code)]

// The build for the comparison of paper leaves out what it does not use, to
// stay small.
#[cfg(any(feature = "engine", not(feature = "paper")))]
mod document;
#[cfg(feature = "engine")]
mod engine;
#[cfg(any(feature = "engine", not(feature = "paper")))]
mod export;
#[cfg(feature = "paper")]
mod paper;
#[cfg(any(feature = "engine", not(feature = "paper")))]
mod sealed;

use wasm_bindgen::prelude::wasm_bindgen;

use tegas_core::json::Json;

/// The text of an error that goes to the page.
fn error(code: Option<&str>, message: &str) -> String {
    Json::Object(vec![
        ("code".into(), code.map_or(Json::Null, Json::str)),
        ("message".into(), Json::str(message)),
    ])
    .to_compact()
}

/// Whether this build holds the PDF engine.
#[wasm_bindgen]
pub fn has_engine() -> bool {
    cfg!(feature = "engine")
}
