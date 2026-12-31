//! What `tegas compare` and the web page `paper.html` share, so that both give
//! the same answer: which PDF to compare with, the check of the page codes, the
//! outcome and the report. No files and no network.

#![forbid(unsafe_code)]

use tegas_core::json::Json;
use tegas_core::page_code::{base32, page_code};
use tegas_paper::{
    check_pdf, original_codes, Code, Error, Kind, Limits, Region, ScanPage, Status, ENCRYPTED_PDF,
    UNREAD_FILTER,
};
use tegas_seal::Container;

/// The sentence that ends every report.
pub const NOTE: &str = "The answer covers only the pictures in this report, as another program may show a PDF differently: keep and use those pictures, not the scan PDF. This compares pictures. It does not say that the paper or the signatures are genuine. A person decides.";

/// What the paper is compared with.
pub struct Original {
    /// Only the pages that are compared.
    pub pdf: Vec<u8>,
    pub pages: u32,
    /// The 52 characters that the page codes of this document hold.
    pub hash: Option<String>,
    /// Pages of the PDF after those, without a code, such as a signature page.
    pub left_out: Vec<u32>,
    /// `made-again` or `not-checked` for a sealed file, `not-sealed` for a PDF.
    pub source: &'static str,
    pub signatures: Option<String>,
}

/// What `verify` said about a sealed file.
pub struct Verdict<'a> {
    pub content_unchanged: bool,
    /// `yes`, `no` or anything else when it was not checked.
    pub pdf_matches_source: &'a str,
    pub signed: usize,
    pub required: usize,
    pub confirmed: usize,
    pub logins: usize,
    /// `verify` fails the file.
    pub failed: bool,
}

/// Why there is nothing to compare with.
#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    /// The PDF cannot be read.
    Unreadable,
    /// The PDF is over the bounds, encrypted or has a filter that is not read.
    Pdf(Error),
    /// The page codes of the PDF do not belong to one whole document.
    Codes,
    /// The contents of the sealed file were changed after sealing.
    Changed,
    /// The PDF in the sealed file was not made from its source.
    NotFromSource,
}

/// Why a scan could not be read, in words, with what to do where there is
/// something to do.
pub fn scan_words(error: &Error) -> String {
    match error {
        Error::Unreadable(what) if [ENCRYPTED_PDF, UNREAD_FILTER].contains(what) => {
            format!("{error}; save the scan as PNG or JPEG and try again")
        }
        _ => error.to_string(),
    }
}

/// Holds the PDF of the original to the bounds, before `lopdf` reads it.
fn bounded(pdf: &[u8]) -> Result<(), Refused> {
    check_pdf(pdf, &Limits::default(), "the original PDF").map_err(Refused::Pdf)
}

/// The PDF of a sealed file, after `verify` made it again from the source.
pub fn from_sealed(container: &Container, verdict: &Verdict) -> Result<Original, Refused> {
    if !verdict.content_unchanged {
        return Err(Refused::Changed);
    }
    let source = match verdict.pdf_matches_source {
        "yes" => "made-again",
        "no" => return Err(Refused::NotFromSource),
        _ => "not-checked",
    };
    let failed = if verdict.failed {
        ". `tegas verify` FAILS this file"
    } else {
        ""
    };
    let signatures = format!(
        "{} of {} signers signed, {} of {} logins confirmed with your lists{failed}. `tegas verify` gives the full answer",
        verdict.signed, verdict.required, verdict.confirmed, verdict.logins
    );

    // The page code of the sealed source, not the one read from the PDF.
    let (profile_id, profile) = container.profile();
    let (theme_id, theme) = container.theme();
    let profiles = |id: &str| (id == profile_id).then(|| profile.to_vec());
    let names: Vec<String> = container.attachments().keys().cloned().collect();
    let checked = tegas_core::check_sealed(
        container.source(),
        &tegas_core::Options {
            profiles: &profiles,
            attachments: &names,
            baseline: None,
        },
    );
    let hash = page_code(
        container.source(),
        &checked,
        &profiles,
        theme_id,
        theme,
        container.attachments(),
    )
    .map(|h| base32(&h));
    bounded(container.pdf())?;
    let pages = lopdf::Document::load_mem(container.pdf())
        .map_err(|_| Refused::Unreadable)?
        .get_pages()
        .len();
    Ok(Original {
        pdf: container.pdf().to_vec(),
        pages: pages as u32,
        hash,
        left_out: Vec::new(),
        source,
        signatures: Some(signatures),
    })
}

/// An export or a final PDF: its own page codes say what its pages are.
pub fn from_pdf(bytes: Vec<u8>) -> Result<Original, Refused> {
    bounded(&bytes)?;
    let read = original_codes(&bytes, &Limits::default()).map_err(|_| Refused::Unreadable)?;
    let codes: Vec<Option<&Code>> = read.iter().map(Option::as_ref).collect();
    let mut pages = codes.len() as u32;
    let mut hash = None;
    if let Some(first) = codes.iter().flatten().next() {
        let fits = (1u32..).zip(&codes).all(|(n, code)| {
            code.is_none_or(|c| c.hash == first.hash && c.pages == first.pages && c.page == n)
        });
        if !fits || first.pages > pages {
            return Err(Refused::Codes);
        }
        pages = first.pages;
        hash = Some(first.hash.clone());
    }
    let left_out: Vec<u32> = (pages + 1..=codes.len() as u32).collect();
    let pdf = if left_out.is_empty() {
        bytes
    } else {
        let mut document = lopdf::Document::load_mem(&bytes).map_err(|_| Refused::Unreadable)?;
        document.delete_pages(&left_out);
        // What only the pages left out used goes too: the bounds refuse a tree
        // that names a page which is not there.
        document.prune_objects();
        let mut out = Vec::new();
        document
            .save_to(&mut out)
            .map_err(|_| Refused::Unreadable)?;
        out
    };
    Ok(Original {
        pdf,
        pages,
        hash,
        left_out,
        source: "not-sealed",
        signatures: None,
    })
}

/// The number of the first scanned page without a page code: the one that was
/// asked for, or for a document without page codes 1, if every page of it was
/// scanned. `total` counts the pages of all scan files.
pub fn first_page(asked: Option<u32>, original: &Original, total: usize) -> Option<u32> {
    let by_order = original.hash.is_none() && total == original.pages as usize;
    asked.or(by_order.then_some(1))
}

/// Holds a compared page to the page code of the original.
pub fn settle(page: &mut ScanPage, original: &Original) {
    if let Some(code) = &page.code {
        if original.hash.as_ref() != Some(&code.hash) {
            page.status = Status::Foreign;
        }
    } else if page.status == Status::Foreign {
        // Counted past the last page: nothing says whose it is.
        page.status = Status::NoPage;
    }
    if page.status == Status::Foreign {
        page.page = None;
        page.identity_checked = false;
        page.edge_mm = 0.0;
        page.regions.clear();
        page.marked = None;
    }
}

pub fn status_name(status: Status) -> &'static str {
    match status {
        Status::Compared => "compared",
        Status::ComparedCoarse => "compared-coarse",
        Status::TooCoarse => "too-coarse",
        Status::Foreign => "another-document",
        Status::NoPage => "no-page-code",
        Status::NotMatched => "not-matched",
        Status::NotPictures => "not-pictures",
        Status::BadCode => "bad-code",
        Status::DoesNotMatch => "does-not-match",
    }
}

/// The name of a kind in the report, and its words.
pub fn kind_name(kind: Kind) -> (&'static str, &'static str) {
    match kind {
        Kind::Different => ("different", "print differs"),
        Kind::Added => ("added", "added ink"),
        Kind::Covered => ("covered", "covered, not checked"),
        Kind::Unclear => ("unclear", "unclear, not checked"),
    }
}

/// The name of the marked picture of page `number`, one that is not taken.
pub fn picture_name(number: u32, taken: &[&str]) -> String {
    let mut name = format!("page-{number}.png");
    let mut copy = 1;
    while taken.contains(&name.as_str()) {
        copy += 1;
        name = format!("page-{number}-{copy}.png");
    }
    name
}

fn object(members: Vec<(&str, Json)>) -> Json {
    Json::Object(members.into_iter().map(|(n, v)| (n.into(), v)).collect())
}

fn text(value: Option<&str>) -> Json {
    value.map_or(Json::Null, Json::str)
}

/// The entry of a scanned page in the report. `in_file` counts from 0.
pub fn entry(file: &str, in_file: usize, page: &ScanPage, picture: Option<&str>) -> Json {
    let number = |v: f32| Json::Number(format!("{v:.1}"));
    let region = |r: &Region| {
        object(vec![
            ("kind", Json::str(kind_name(r.kind).0)),
            ("x", number(r.x)),
            ("y", number(r.y)),
            ("width", number(r.width)),
            ("height", number(r.height)),
        ])
    };
    object(vec![
        ("file", Json::str(file)),
        ("page-in-file", Json::num(in_file + 1)),
        (
            "page",
            page.page.map_or(Json::Null, |n| Json::num(n as usize)),
        ),
        ("result", Json::str(status_name(page.status))),
        (
            "dpi",
            page.dpi
                .map_or(Json::Null, |d| Json::num(d.round() as usize)),
        ),
        ("identity-checked", Json::Bool(page.identity_checked)),
        // 0 when the page was not compared.
        ("edge-mm", Json::num(page.edge_mm.round() as usize)),
        (
            "boxes-mm",
            Json::Array(page.regions.iter().map(region).collect()),
        ),
        ("picture", text(picture)),
    ])
}

/// What all scanned pages say together.
pub struct Outcome {
    pub missing: Vec<u32>,
    pub repeated: Vec<u32>,
    /// 0 nothing found, 1 print differs or does not match, or a page of another
    /// document, 3 a person must look.
    pub exit: u8,
}

/// The outcome of the entries of all scanned pages. A result that is not known
/// here means that a person must look.
pub fn outcome(original: &Original, entries: &[Json]) -> Outcome {
    let result = |e: &Json| {
        e.get("result")
            .and_then(Json::as_str)
            .unwrap_or("")
            .to_string()
    };
    let boxes = |e: &Json| match e.get("boxes-mm") {
        Some(Json::Array(boxes)) => boxes.clone(),
        _ => Vec::new(),
    };
    let number = |e: &Json| match e.get("page") {
        Some(Json::Number(n)) => n.parse::<u32>().ok(),
        _ => None,
    };
    let times = |n: u32| entries.iter().filter(|e| number(e) == Some(n)).count();
    let missing: Vec<u32> = (1..=original.pages).filter(|&n| times(n) == 0).collect();
    let repeated: Vec<u32> = (1..=original.pages).filter(|&n| times(n) > 1).collect();
    let different = kind_name(Kind::Different).0;
    let wrong = entries.iter().any(|e| {
        result(e) == status_name(Status::Foreign)
            || result(e) == status_name(Status::DoesNotMatch)
            || boxes(e)
                .iter()
                .any(|b| b.get("kind").and_then(Json::as_str) == Some(different))
    });
    let compared = [
        status_name(Status::Compared),
        status_name(Status::ComparedCoarse),
    ];
    let look = !missing.is_empty()
        || !repeated.is_empty()
        || original.source == "not-checked"
        || entries
            .iter()
            .any(|e| !boxes(e).is_empty() || !compared.contains(&result(e).as_str()));
    let exit = if wrong {
        1
    } else if look {
        3
    } else {
        0
    };
    Outcome {
        missing,
        repeated,
        exit,
    }
}

/// JSON as it is written for a report: the characters that a terminal or a
/// viewer acts on, such as those that turn the direction of text, are written
/// as `\u` escapes. Outside strings, JSON has none of them.
pub fn printable(json: String) -> String {
    let acts = |c: char| {
        matches!(c, '\u{7f}'..='\u{9f}' | '\u{61c}' | '\u{200e}' | '\u{200f}'
            | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    };
    if !json.contains(acts) {
        return json;
    }
    json.chars()
        .map(|c| match acts(c) {
            true => format!("\\u{:04x}", u32::from(c)),
            false => c.to_string(),
        })
        .collect()
}

/// The JSON report. `name` is that of the file the paper was compared with.
pub fn report(original: &Original, name: &str, entries: Vec<Json>, outcome: &Outcome) -> Json {
    let numbers = |list: &[u32]| Json::Array(list.iter().map(|&n| Json::num(n as usize)).collect());
    object(vec![
        ("compare-version", Json::str("1")),
        ("status", Json::str("preview")),
        ("exit-code", Json::num(outcome.exit.into())),
        ("original", Json::str(name)),
        ("original-pdf", Json::str(original.source)),
        ("signatures", text(original.signatures.as_deref())),
        ("pages-of-original", Json::num(original.pages as usize)),
        ("pages-left-out", numbers(&original.left_out)),
        ("scanned", Json::Array(entries)),
        ("missing", numbers(&outcome.missing)),
        ("repeated", numbers(&outcome.repeated)),
        ("note", Json::str(NOTE)),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_writes_what_a_terminal_acts_on_as_escapes() {
        let name = "a\u{202e}fdp.exe\u{9b}2J\u{7f}";
        let json = printable(Json::str(name).to_compact());
        assert_eq!(json, r#""a\u202efdp.exe\u009b2J\u007f""#);
        assert_eq!(tegas_core::json::parse(&json, 1), Ok(Json::str(name)));
    }

    #[test]
    fn an_original_over_the_bounds_is_refused_before_it_is_opened() {
        let refused = |body: &str| {
            let pdf = format!("%PDF-1.7\n{body}\n%%EOF\n").into_bytes();
            match from_pdf(pdf) {
                Err(Refused::Pdf(why)) => why,
                other => panic!("{:?}", other.map(|o| o.pages)),
            }
        };
        let why = refused("trailer<</Encrypt 1 0 R>>");
        assert_eq!(why, Error::Unreadable(ENCRYPTED_PDF));
        assert!(scan_words(&why).ends_with("save the scan as PNG or JPEG and try again"));
        let why = refused("1 0 obj<</Length 1/Filter/JBIG2Decode>>stream\nx\nendstream endobj");
        assert_eq!(why, Error::Unreadable(UNREAD_FILTER));
        let why = refused(
            "1 0 obj<</Subtype/Image/Width 90000/Height 90000>>stream\nx\nendstream endobj",
        );
        assert_eq!(why, Error::TooLarge("the original PDF"));
    }

    #[test]
    fn the_new_results_have_their_exit() {
        let original = Original {
            pdf: Vec::new(),
            pages: 1,
            hash: None,
            left_out: Vec::new(),
            source: "not-sealed",
            signatures: None,
        };
        for (status, exit) in [
            (Status::NotPictures, 3),
            (Status::BadCode, 3),
            (Status::DoesNotMatch, 1),
        ] {
            let page = ScanPage {
                page: (status == Status::DoesNotMatch).then_some(1),
                code: None,
                status,
                dpi: None,
                identity_checked: false,
                edge_mm: 0.0,
                regions: Vec::new(),
                marked: None,
            };
            let entries = [entry("scan", 0, &page, None)];
            assert_eq!(outcome(&original, &entries).exit, exit, "{status:?}");
        }
    }
}
