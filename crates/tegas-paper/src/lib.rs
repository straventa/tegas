//! Compares a scan or photo of a printed page with the page of its PDF, and
//! marks what differs. No files and no network.
//!
//! It compares pictures. It does not say that a paper or a signature is
//! genuine: a page code and a QR are copied along with a page, and a person
//! decides.
//!
//! In a native build a panic of one of the decoders is caught and reported as
//! unreadable input. In WebAssembly it cannot be caught and ends the module: a
//! web page must run each comparison in a worker that it can end, after a trap
//! or a deadline, and report the file as unreadable.

mod fit;
mod glyph;
mod guard;
mod image;
mod ink;
mod input;
mod level;
mod local;
mod page;
mod pictures;
mod regions;

use std::fmt;

pub use crate::guard::{ENCRYPTED_PDF, UNREAD_FILTER};
use crate::image::Gray;
pub use crate::input::check_pdf;
pub use crate::page::Code;

/// Pixels of one millimetre in the frame in which pages are compared (300 dpi).
const MM: f64 = 300.0 / 25.4;

/// Bounds on what is read. A scan comes from anyone.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Bytes of the reference PDF and of the scan, each.
    pub max_bytes: usize,
    /// Pages of the reference PDF and of the scan, each.
    pub max_pages: usize,
    /// Pixels of one page.
    pub max_pixels: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_bytes: 100 << 20,
            max_pages: 100,
            max_pixels: 50_000_000,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    pub limits: Limits,
    /// The page number of a scanned page that has no page code, from 1. The
    /// pages after it in the same scan count on from there.
    pub page: Option<u32>,
    /// Compare only this page of the scan, from 0, for a caller that shows one
    /// page at a time. `page` is still that of the first page of the file.
    pub only: Option<usize>,
}

/// Why nothing could be compared.
#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    /// A photo in the HEIC format.
    Heic,
    /// Neither PDF, PNG nor JPEG.
    UnknownFormat,
    /// Over one of the [`Limits`].
    TooLarge(&'static str),
    Unreadable(&'static str),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Heic => {
                f.write_str("HEIC photos are not read; save the photo as JPEG or PNG and try again")
            }
            Error::UnknownFormat => f.write_str("the scan is not a PDF, PNG or JPEG file"),
            Error::TooLarge(what) => write!(f, "{what} is too large"),
            Error::Unreadable(what) => write!(f, "{what} cannot be read"),
        }
    }
}

impl std::error::Error for Error {}

/// What a marked region says.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// The print is not what the original says.
    Different,
    /// Ink that the original does not have.
    Added,
    /// Print under added ink or a stamp: not checked.
    Covered,
    /// Too faint, too blurred or outside the picture: not checked.
    Unclear,
}

/// A marked box, in millimetres from the top left corner of the page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Region {
    pub kind: Kind,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Compared,
    /// Compared, but at under 250 dpi small marks can be missed.
    ComparedCoarse,
    /// Under 150 dpi: not checked.
    TooCoarse,
    /// The page code names another document, version or page count.
    Foreign,
    /// No page code was read and no page number was given.
    NoPage,
    /// The page could not be laid over the original.
    NotMatched,
    /// The page of a scan PDF is not one picture alone, or the file has a form,
    /// layers or a script: a reader could show what would not be compared, so
    /// nothing was. Invisible text, as text recognition leaves it, is allowed.
    NotPictures,
    /// The page shows a `TEGAS` code that is not valid, or several that say
    /// different things. It was not compared.
    BadCode,
    /// The print can be read and is not that of the original, such as after a
    /// removed line, so that nothing under it lines up. It is marked Unclear as
    /// a whole, but it is a difference, not a poor scan.
    DoesNotMatch,
}

#[derive(Clone, Debug)]
pub struct ScanPage {
    /// The page of the original that it was taken for, from 1.
    pub page: Option<u32>,
    pub code: Option<Code>,
    pub status: Status,
    /// Measured on the fitted page, not taken from the file.
    pub dpi: Option<f32>,
    /// Both the scanned page and the original had a readable page code, and
    /// they name the same document, version and page. If not, nothing here says
    /// that the paper is a print of this document, only how it compares.
    pub identity_checked: bool,
    /// On a page that was compared: the outer millimetres of the sheet that
    /// were not, or not fully. A report must name them: "nothing found" never
    /// speaks of them. 0 on a page that was not compared.
    pub edge_mm: f32,
    pub regions: Vec<Region>,
    /// The page as a PNG with the regions drawn on it.
    pub marked: Option<Vec<u8>>,
}

#[derive(Clone, Debug)]
pub struct Report {
    /// One for each page of the scan, in its order.
    pub pages: Vec<ScanPage>,
    pub reference_pages: u32,
    /// Pages of the original that no scanned page is.
    pub missing: Vec<u32>,
    /// Pages of the original that more than one scanned page is.
    pub repeated: Vec<u32>,
    /// Scanned pages, from 1, that are not of this document.
    pub foreign: Vec<u32>,
}

/// A reference page as it is compared.
struct Original {
    gray: Gray,
    code: Option<([(f64, f64); 4], String)>,
}

/// A page of the original PDF, drawn, with its code.
fn draw_original(pdf: &input::Pdf, index: usize, limits: &Limits) -> Result<Original, Error> {
    let gray = pdf.draw(index, limits)?.gray();
    // Only a code that can be read as one, and the only one.
    let mut found = page::find_all(&gray);
    found.retain(|(_, t)| Code::parse(t).is_some());
    let code = found.pop().filter(|_| found.is_empty());
    Ok(Original { gray, code })
}

/// The page code of each page of an original PDF, read from the page as it is
/// printed; `None` for a page without exactly one valid code.
pub fn original_codes(pdf: &[u8], limits: &Limits) -> Result<Vec<Option<Code>>, Error> {
    let pdf = input::Pdf::original(pdf, limits)?;
    (0..pdf.pages())
        .map(|i| {
            let page = draw_original(&pdf, i, limits)?;
            Ok(page.code.and_then(|(_, t)| Code::parse(&t)))
        })
        .collect()
}

/// The number of pages of a scan file, within the bounds.
pub fn scan_pages(scan: &[u8], limits: &Limits) -> Result<usize, Error> {
    Ok(input::Scan::open(scan, limits)?.pages())
}

/// Compares each page of `scan` (PDF, PNG or JPEG) with its page of the
/// `reference` PDF.
pub fn compare(reference: &[u8], scan: &[u8], options: &Options) -> Result<Report, Error> {
    let limits = &options.limits;
    let original = input::Pdf::original(reference, limits)?;
    let scan = input::Scan::open(scan, limits)?;
    let count = original.pages() as u32;
    let mut pages = Vec::new();
    // The last reference page that was drawn: clean runs ask for it again.
    let mut drawn: Option<(u32, Original)> = None;
    let asked = |i: &usize| options.only.is_none_or(|only| only == *i);
    for index in (0..scan.pages()).filter(asked) {
        let Some(picture) = scan.page(index, limits)? else {
            pages.push(ScanPage {
                page: None,
                code: None,
                status: Status::NotPictures,
                dpi: None,
                identity_checked: false,
                edge_mm: 0.0,
                regions: Vec::new(),
                marked: None,
            });
            continue;
        };
        let mut codes = page::find_all(&picture.gray());
        let bad = codes.len() > 1 || codes.iter().any(|(_, t)| Code::parse(t).is_none());
        let found = codes.pop().filter(|_| !bad);
        let code = found.as_ref().and_then(|(_, text)| Code::parse(text));
        let given = options.page.map(|p| p.saturating_add(index as u32));
        let number = code.as_ref().map(|c| c.page).or(given);
        let mut result = ScanPage {
            page: None,
            code: code.clone(),
            status: Status::NoPage,
            dpi: None,
            identity_checked: false,
            edge_mm: 0.0,
            regions: Vec::new(),
            marked: None,
        };
        if bad {
            result.status = Status::BadCode;
            pages.push(result);
            continue;
        }
        let Some(number) = number else {
            pages.push(result);
            continue;
        };
        if number == 0 || number > count || code.as_ref().is_some_and(|c| c.pages != count) {
            result.status = Status::Foreign;
            pages.push(result);
            continue;
        }
        if drawn.as_ref().is_none_or(|d| d.0 != number) {
            let page = draw_original(&original, number as usize - 1, limits)?;
            drawn = Some((number, page));
        }
        let original = &drawn.as_ref().expect("drawn above").1;
        let printed = original.code.as_ref().and_then(|(_, t)| Code::parse(t));
        if let (Some(ours), Some(theirs)) = (&printed, &code) {
            if ours.hash != theirs.hash || ours.page != theirs.page {
                result.status = Status::Foreign;
                pages.push(result);
                continue;
            }
        }
        result.page = Some(number);
        result.identity_checked = printed.is_some() && code.is_some();
        let corners = match (&found, &original.code) {
            (Some((s, _)), Some((r, _))) if code.is_some() => Some((*r, *s)),
            _ => None,
        };
        ink::compare(
            &original.gray,
            &picture,
            corners,
            original.code.as_ref(),
            result.identity_checked,
            &mut result,
        );
        pages.push(result);
    }
    let times = |n: u32| pages.iter().filter(|p| p.page == Some(n)).count();
    Ok(Report {
        reference_pages: count,
        missing: (1..=count).filter(|&n| times(n) == 0).collect(),
        repeated: (1..=count).filter(|&n| times(n) > 1).collect(),
        foreign: (1u32..)
            .zip(&pages)
            .filter(|(_, p)| p.status == Status::Foreign)
            .map(|(i, _)| i)
            .collect(),
        pages,
    })
}
