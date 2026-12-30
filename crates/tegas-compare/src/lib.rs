//! What `tegas compare` and the web page `paper.html` share, so that both give
//! the same answer: which PDF to compare with, the check of the page codes, the
//! outcome and the report. No files and no network.

#![forbid(unsafe_code)]

use tegas_core::json::Json;
use tegas_core::page_code::{base32, page_code};
use tegas_paper::{compare, Code, Kind, Options, Region, ScanPage, Status};
use tegas_seal::Container;

/// The sentence that ends every report.
pub const NOTE: &str = "This compares pictures. It does not say that the paper or the signatures are genuine. A person decides.";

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
    /// The page codes of the PDF do not belong to one whole document.
    Codes,
    /// The contents of the sealed file were changed after sealing.
    Changed,
    /// The PDF in the sealed file was not made from its source.
    NotFromSource,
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

/// A PDF with one blank page. Comparing a PDF with it reads the page codes of
/// that PDF and little else.
const BLANK: &[u8] = b"%PDF-1.7\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]>>endobj\ntrailer<</Root 1 0 R>>\n%%EOF\n";

/// An export or a final PDF: its own page codes say what its pages are.
pub fn from_pdf(bytes: Vec<u8>) -> Result<Original, Refused> {
    let read = compare(BLANK, &bytes, &Options::default()).map_err(|_| Refused::Unreadable)?;
    let codes: Vec<Option<&Code>> = read.pages.iter().map(|p| p.code.as_ref()).collect();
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

fn scanned(
    file: &str,
    in_file: usize,
    page: Option<u32>,
    result: &str,
    dpi: Option<f32>,
    regions: &[Region],
    picture: Option<&str>,
) -> Json {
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
        ("page", page.map_or(Json::Null, |n| Json::num(n as usize))),
        ("result", Json::str(result)),
        (
            "dpi",
            dpi.map_or(Json::Null, |d| Json::num(d.round() as usize)),
        ),
        (
            "boxes-mm",
            Json::Array(regions.iter().map(region).collect()),
        ),
        ("picture", text(picture)),
    ])
}

/// The entry of a scanned page in the report. `in_file` counts from 0.
pub fn entry(file: &str, in_file: usize, page: &ScanPage, picture: Option<&str>) -> Json {
    scanned(
        file,
        in_file,
        page.page,
        status_name(page.status),
        page.dpi,
        &page.regions,
        picture,
    )
}

/// The entry of a scanned page that could not be read at all.
pub fn unread(file: &str, in_file: usize) -> Json {
    scanned(file, in_file, None, "not-read", None, &[], None)
}

/// What all scanned pages say together.
pub struct Outcome {
    pub missing: Vec<u32>,
    pub repeated: Vec<u32>,
    /// 0 nothing found, 1 print differs or a page of another document, 3 a
    /// person must look.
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
