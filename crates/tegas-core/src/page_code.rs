//! The page code: what a printed page of a PDF says about the document it
//! came from (SPEC section 4). It names a document and a page. It does not
//! show that the words on the paper are unchanged, as it can be copied.

use std::collections::BTreeMap;

use sha2::{Digest, Sha256};

use crate::Report;

/// The letters of base32 as Crockford chose them: no I, L, O or U.
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// `frame(label, a, b, ...)` of SEAL section 4.4.
pub fn frame(label: &str, parts: &[&[u8]]) -> Vec<u8> {
    let mut out = Vec::new();
    for part in std::iter::once(&label.as_bytes()).chain(parts) {
        out.extend_from_slice(&(part.len() as u64).to_be_bytes());
        out.extend_from_slice(part);
    }
    out
}

/// The hash of a document that asks for a page code with `page-code: yes`.
/// `profiles` gives the bytes of the profile of the document, `theme` is the
/// theme it is shown with, and `files` holds at least the files it names.
/// `None` when the document asks for no code, or when a part is missing.
///
/// A profile that declares the key takes it over. The caller's renderer knows
/// that and prints no code then.
pub fn page_code(
    source: &[u8],
    report: &Report,
    profiles: &dyn Fn(&str) -> Option<Vec<u8>>,
    theme_id: &str,
    theme: &[u8],
    files: &BTreeMap<String, Vec<u8>>,
) -> Option<[u8; 32]> {
    let document = report.document.as_ref()?;
    if document.front_value("page-code") != Some("yes") {
        return None;
    }
    let standard = crate::format(source).ok()?;
    let id = document.front_value("profile")?;
    let hash = |bytes: &[u8]| <[u8; 32]>::from(Sha256::digest(bytes));
    let used = document.referenced_files();
    let mut named = Vec::new();
    for name in &used {
        named.push((name.as_bytes(), hash(files.get(name)?)));
    }
    let (source, profile, theme) = (hash(standard.as_bytes()), hash(&profiles(id)?), hash(theme));
    let mut parts: Vec<&[u8]> = vec![
        &source,
        id.as_bytes(),
        &profile,
        theme_id.as_bytes(),
        &theme,
    ];
    for (name, file) in &named {
        parts.push(name);
        parts.push(file);
    }
    Some(hash(&frame("tegas-page-code-v1", &parts)))
}

/// The 52 base32 characters of a hash. The last holds one bit and four zeros.
pub fn base32(hash: &[u8; 32]) -> String {
    let bit = |i: usize| hash.get(i / 8).map_or(0, |b| (b >> (7 - i % 8)) & 1);
    (0..52)
        .map(|at| {
            let value = (0..5).fold(0, |v, i| v << 1 | bit(at * 5 + i));
            char::from(ALPHABET[usize::from(value)])
        })
        .collect()
}

/// The code as it is printed: the first 16 characters in groups of four.
pub fn printed(hash: &[u8; 32]) -> String {
    let all = base32(hash);
    [&all[0..4], &all[4..8], &all[8..12], &all[12..16]].join("-")
}

/// The text of the QR code of page `page` of `pages`.
pub fn payload(hash: &[u8; 32], page: usize, pages: usize) -> String {
    format!("TEGAS1 {page}/{pages} {}", base32(hash))
}
