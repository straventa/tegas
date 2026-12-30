//! The comparison of paper for `web/paper.html`, in a module of its own. What it
//! decides is in `tegas-compare`, which the command uses too.
//!
//! The page compares one scanned page at a time, so that it can show progress,
//! stop, and end a run that takes too long.

use js_sys::Uint8Array;
use wasm_bindgen::prelude::wasm_bindgen;

use tegas_compare::{Original, Refused, Verdict};
use tegas_core::json::{parse, Json};
use tegas_paper::{
    check_pdf, compare, Error, Limits, Options, ScanPage, Status, ENCRYPTED_PDF, UNREAD_FILTER,
};
use tegas_seal::Container;

use crate::error;

/// Why a scan could not be read. The page has words for the codes.
fn unread(why: &Error) -> String {
    let code = match why {
        Error::Unreadable(what) if *what == ENCRYPTED_PDF => Some("encrypted"),
        Error::Unreadable(what) if *what == UNREAD_FILTER => Some("filter"),
        _ => None,
    };
    error(code, &tegas_compare::scan_words(why))
}

fn refused(why: Refused) -> String {
    let code = match why {
        Refused::Pdf(Error::Unreadable(what)) if what == ENCRYPTED_PDF => "original-encrypted",
        Refused::Pdf(Error::Unreadable(what)) if what == UNREAD_FILTER => "original-filter",
        Refused::Pdf(_) => "unreadable",
        Refused::Unreadable => "unreadable",
        Refused::Codes => "codes",
        Refused::Changed => "changed",
        Refused::NotFromSource => "not-from-source",
    };
    error(Some(code), "Nothing was compared.")
}

/// The verdict of `verify`, from the JSON of the engine module.
fn from_sealed(bytes: &[u8], verify: &str) -> Result<Original, String> {
    let container =
        Container::open(bytes).map_err(|p| error(Some("not-sealed"), &p.to_string()))?;
    let report = parse(verify, 16).map_err(|e| error(None, e))?;
    let text = |name: &str| report.get(name).and_then(Json::as_str).unwrap_or("");
    let number = |name: &str| match report.get(name) {
        Some(Json::Number(n)) => n.parse::<usize>().unwrap_or(0),
        _ => 0,
    };
    let verdict = Verdict {
        content_unchanged: text("content-unchanged") == "yes",
        pdf_matches_source: text("pdf-matches-source"),
        signed: number("signed"),
        required: number("required"),
        confirmed: number("logins-confirmed"),
        logins: number("logins"),
        failed: number("exit-code") == 1,
    };
    tegas_compare::from_sealed(&container, &verdict).map_err(refused)
}

/// The pages of a scan file.
fn count(scan: &[u8]) -> Result<usize, String> {
    let limits = Limits::default();
    if scan.len() > limits.max_bytes {
        return Err(unread(&Error::TooLarge("the scan")));
    }
    // A picture is one page. What is not a picture or a PDF says so when it is
    // compared.
    if !scan.starts_with(b"%PDF-") {
        return Ok(1);
    }
    // Before `lopdf` reads it, here and in `one_page`.
    check_pdf(scan, &limits, "the scan").map_err(|e| unread(&e))?;
    let pages = lopdf::Document::load_mem(scan)
        .map(|d| d.get_pages().len())
        .unwrap_or(1);
    if pages > limits.max_pages {
        return Err(unread(&Error::TooLarge("the number of pages of the scan")));
    }
    Ok(pages.max(1))
}

/// A PDF that holds only page `index`, from 0, of `scan`, which `count` has
/// held to the bounds.
fn one_page(scan: &[u8], index: usize) -> Option<Vec<u8>> {
    let mut document = lopdf::Document::load_mem(scan).ok()?;
    let others: Vec<u32> = (1..=document.get_pages().len() as u32)
        .filter(|&n| n as usize != index + 1)
        .collect();
    document.delete_pages(&others);
    document.prune_objects();
    let mut out = Vec::new();
    document.save_to(&mut out).ok()?;
    Some(out)
}

/// A compared page: its entry in the report, and its marked picture.
#[wasm_bindgen(getter_with_clone)]
pub struct Compared {
    pub entry: String,
    pub picture: Option<Uint8Array>,
}

/// What the paper is compared with.
#[wasm_bindgen]
pub struct Paper {
    original: Original,
}

#[wasm_bindgen]
impl Paper {
    /// `file` is a PDF, or a sealed file with `verify`, the answer of `verify`
    /// for it.
    #[wasm_bindgen(constructor)]
    pub fn new(file: &[u8], verify: Option<String>) -> Result<Paper, String> {
        let original = match verify {
            Some(verify) => from_sealed(file, &verify)?,
            None => tegas_compare::from_pdf(file.to_vec()).map_err(refused)?,
        };
        Ok(Paper { original })
    }

    /// The pages of one scan file.
    pub fn count(scan: &[u8]) -> Result<usize, String> {
        count(scan)
    }

    /// Compares page `index`, from 0, of a scan file. `before` counts the pages
    /// of the files before it and `total` those of all files. `asked` is the
    /// page number of the first scanned page, if the person gave one. `taken`
    /// is the names of the pictures so far, one on each line.
    #[allow(clippy::too_many_arguments)]
    pub fn page(
        &self,
        scan: &[u8],
        name: &str,
        index: usize,
        before: usize,
        total: usize,
        asked: Option<u32>,
        taken: &str,
    ) -> Result<Compared, String> {
        let single;
        let bytes = if count(scan)? > 1 {
            single = one_page(scan, index).ok_or_else(|| error(None, "the scan cannot be read"))?;
            &single[..]
        } else {
            scan
        };
        let number = tegas_compare::first_page(asked, &self.original, total)
            .map(|n| n.saturating_add((before + index) as u32));
        let limits = Limits::default();
        let read = |page| -> Result<ScanPage, String> {
            let mut pages = compare(&self.original.pdf, bytes, &Options { limits, page })
                .map_err(|e| unread(&e))?
                .pages;
            // More than one page here would be a PDF that could not be split:
            // to take the first would pass over the others.
            match pages.pop() {
                Some(page) if pages.is_empty() => Ok(page),
                _ => Err(error(None, "the scan cannot be read")),
            }
        };
        let mut page = read(None)?;
        if number.is_some() && page.status == Status::NoPage {
            page = read(number)?;
        }
        tegas_compare::settle(&mut page, &self.original);
        let taken: Vec<&str> = taken.lines().collect();
        let picture = page
            .page
            .filter(|_| page.marked.is_some())
            .map(|n| tegas_compare::picture_name(n, &taken));
        Ok(Compared {
            entry: tegas_compare::entry(name, index, &page, picture.as_deref()).to_compact(),
            picture: page
                .marked
                .as_deref()
                .filter(|_| picture.is_some())
                .map(Uint8Array::from),
        })
    }

    /// The JSON report, from the entries of all scanned pages.
    pub fn report(&self, name: &str, entries: Vec<String>) -> Result<String, String> {
        let entries = entries
            .iter()
            .map(|e| parse(e, 8).map_err(|e| error(None, e)))
            .collect::<Result<Vec<Json>, String>>()?;
        let outcome = tegas_compare::outcome(&self.original, &entries);
        Ok(tegas_compare::report(&self.original, name, entries, &outcome).to_pretty() + "\n")
    }
}

#[cfg(test)]
mod tests {
    use super::count;

    /// A scan PDF is held to the bounds before `lopdf` opens it.
    #[test]
    fn a_scan_is_bounded_before_it_is_opened() {
        let pdf = |body: &str| format!("%PDF-1.7\n{body}\n%%EOF\n").into_bytes();
        let fine = pdf("1 0 obj<</Type/Catalog>>endobj");
        assert_eq!(count(&fine), Ok(1));
        let encrypted = pdf("trailer<</Encrypt 1 0 R>>");
        let why = count(&encrypted).unwrap_err();
        assert!(
            why.contains("\"encrypted\"") && why.contains("PNG or JPEG"),
            "{why}"
        );
        let filter = pdf("1 0 obj<</Length 1/Filter/LZWDecode>>stream\nx\nendstream endobj");
        let why = count(&filter).unwrap_err();
        assert!(
            why.contains("\"filter\"") && why.contains("PNG or JPEG"),
            "{why}"
        );
        let huge =
            pdf("1 0 obj<</Subtype/Image/Width 90000/Height 90000>>stream\nx\nendstream endobj");
        let why = count(&huge).unwrap_err();
        assert!(why.contains("too large"), "{why}");
    }
}
