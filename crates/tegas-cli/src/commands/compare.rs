//! `tegas compare`: a scan or photo of a printed document against the PDF of
//! its sealed file, or against a PDF of it. It compares pictures and judges
//! nothing else.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

use tegas_compare::{kind_name, Original, Refused, Verdict, NOTE};
use tegas_core::json::Json;
use tegas_paper::{
    compare, scan_pages, Error, Limits, Options, ScanPage, Status, ENCRYPTED_PDF, UNREAD_FILTER,
};
use tegas_seal::{Container, VerifyOptions, MAX_FINAL, MAX_SEALED};

use crate::context::{self, Format, Global, Outcome};
use crate::engine::Engine;
use crate::state::{self, now};

/// The time that comparing may take for each page of a scan file, so that a
/// crafted file cannot hold the command for ever.
const PER_PAGE: Duration = Duration::from_secs(60);

#[derive(clap::Args)]
pub struct Args {
    /// Scans or photos of the printed pages: PDF, PNG or JPEG, not HEIC
    #[arg(required = true, value_name = "SCAN")]
    scans: Vec<PathBuf>,
    /// What the paper is compared with: the sealed file, or a PDF of the
    /// document
    #[arg(long, value_name = "FILE")]
    with: PathBuf,
    /// The page number of the first scanned page, for scans without a readable
    /// page code. The scanned pages after it count on
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(u32).range(1..))]
    page: Option<u32>,
    /// A folder for marked pictures of the pages and report.json
    #[arg(short, long, value_name = "DIR")]
    output: Option<PathBuf>,
    /// Replace files in the folder if they are there
    #[arg(long)]
    force: bool,
    /// The same as --format json
    #[arg(long)]
    json: bool,
}

/// One scanned page and where it came from.
struct Scanned {
    file: usize,
    in_file: usize,
    page: ScanPage,
}

pub fn run(args: &Args, global: &Global) -> Result<Outcome, String> {
    let report_file = args.output.as_ref().map(|d| d.join("report.json"));
    if let Some(path) = &report_file {
        state::may_write(path, args.force)?;
    }
    let original = original(&args.with, global)?;
    let scanned = scan(args, &original)?;

    // The names of the pictures, by the page of the original.
    let mut names: Vec<Option<String>> = Vec::new();
    for s in &scanned {
        let taken: Vec<&str> = names.iter().flatten().map(String::as_str).collect();
        let name = s
            .page
            .page
            .filter(|_| s.page.marked.is_some())
            .map(|number| tegas_compare::picture_name(number, &taken));
        names.push(name.filter(|_| args.output.is_some()));
    }
    let entries: Vec<Json> = scanned
        .iter()
        .zip(&names)
        .map(|(s, name)| {
            let file = args.scans[s.file].display().to_string();
            tegas_compare::entry(&file, s.in_file, &s.page, name.as_deref())
        })
        .collect();
    let found = tegas_compare::outcome(&original, &entries);
    let outcome = match found.exit {
        1 => Outcome::Wrong,
        3 => Outcome::NotChecked,
        _ => Outcome::Right,
    };

    let result = Summary {
        original: &original,
        scanned: &scanned,
        missing: &found.missing,
    };
    let with = args.with.display().to_string();
    let json = tegas_compare::report(&original, &with, entries, &found);
    let json = format!("{}\n", tegas_compare::printable(json.to_pretty()));
    if let (Some(folder), Some(report_file)) = (&args.output, &report_file) {
        std::fs::create_dir_all(folder)
            .map_err(|e| format!("cannot make {}: {e}", folder.display()))?;
        let pictures: Vec<(PathBuf, &[u8])> = scanned
            .iter()
            .zip(&names)
            .filter_map(|(s, name)| Some((folder.join(name.as_ref()?), s.page.marked.as_deref()?)))
            .collect();
        for (path, _) in &pictures {
            state::may_write(path, args.force)?;
        }
        for (path, bytes) in pictures {
            state::write(&path, bytes, args.force)?;
        }
        state::write(report_file, json.as_bytes(), args.force)?;
    }
    context::print(&if args.json || global.format == Format::Json {
        json
    } else {
        result.text(args)
    })?;
    Ok(outcome)
}

/// Reads `--with`, which is a sealed file or a PDF, by what is in it.
fn original(path: &Path, global: &Global) -> Result<Original, String> {
    let bytes = context::read_limited(path, MAX_SEALED.max(MAX_FINAL))?;
    if bytes.starts_with(b"%PDF-") {
        // Its pages are drawn to read their codes, within the same time.
        let late = |late| format!("{}: {late}", context::safe_path(path));
        let (bytes, pages) = counted(bytes, Limits::default()).map_err(late)?;
        let pages = pages.unwrap_or(1);
        let time = PER_PAGE * u32::try_from(pages.max(1)).unwrap_or(1);
        within(time, move || tegas_compare::from_pdf(bytes))
            .map_err(late)?
            .map_err(|why| refused(path, why))
    } else {
        from_sealed(path, &bytes, global)
    }
}

/// Why nothing was compared, in the words of the command.
fn refused(path: &Path, why: Refused) -> String {
    let shown = context::safe_path(path);
    match why {
        Refused::Pdf(Error::Unreadable(what)) if what == ENCRYPTED_PDF => format!(
            "the PDF {shown} is encrypted. Nothing was compared. Use a copy without a password"
        ),
        Refused::Pdf(Error::Unreadable(what)) if what == UNREAD_FILTER => format!(
            "{shown} is {what}. Nothing was compared. Export the PDF again with tegas, or use the sealed file"
        ),
        Refused::Pdf(Error::TooLarge(_)) => format!("the PDF {shown} is too large"),
        Refused::Pdf(_) => format!("the PDF {shown} cannot be read"),
        Refused::Unreadable => format!("the PDF {shown} cannot be read"),
        Refused::Codes => {
            format!("the page codes of {shown} do not belong to one whole document")
        }
        Refused::Changed => format!(
            "the contents of {shown} were changed after sealing. Nothing was compared. See `tegas verify`"
        ),
        Refused::NotFromSource => format!(
            "the PDF in {shown} was not made from its source. Nothing was compared. See `tegas verify`"
        ),
    }
}

/// The PDF of a sealed file, after it was made again from the source.
fn from_sealed(path: &Path, bytes: &[u8], global: &Global) -> Result<Original, String> {
    let shown = context::safe_path(path);
    let container = Container::open(bytes)
        .map_err(|p| format!("{shown} is not a PDF or a sealed file that opens. {p}"))?;
    let (trusted, keys) = (global.trusted_list()?, global.key_list()?);
    let engine = Engine;
    let report = tegas_seal::verify(
        bytes,
        &VerifyOptions {
            renderer: Some(&engine),
            ..VerifyOptions::new(&trusted, &keys, now())
        },
    );
    let (signed, required) = report.signed();
    let (confirmed, logins) = report.logins();
    let verdict = Verdict {
        content_unchanged: report.content_unchanged,
        pdf_matches_source: report.pdf_matches_source,
        signed,
        required,
        confirmed,
        logins,
        failed: report.exit_code() == 1,
    };
    tegas_compare::from_sealed(&container, &verdict).map_err(|why| refused(path, why))
}

/// Runs `work` on a thread of its own and waits for `time`, no longer. A thread
/// that is late is left running: the command ends then.
fn within<T: Send + 'static>(
    time: Duration,
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, &'static str> {
    let (send, done) = mpsc::channel();
    std::thread::Builder::new()
        .stack_size(8 << 20)
        .spawn(move || {
            let _ = send.send(work());
        })
        .map_err(|_| "cannot start the comparison")?;
    done.recv_timeout(time).map_err(|why| match why {
        RecvTimeoutError::Timeout => "took too long. Nothing was compared",
        RecvTimeoutError::Disconnected => "cannot be read",
    })
}

/// Counts the pages of a file, within the time of one page.
fn counted(
    bytes: Vec<u8>,
    limits: Limits,
) -> Result<(Vec<u8>, Result<usize, Error>), &'static str> {
    within(PER_PAGE, move || {
        let pages = scan_pages(&bytes, &limits);
        (bytes, pages)
    })
}

/// Compares every page of every scan file.
fn scan(args: &Args, original: &Original) -> Result<Vec<Scanned>, String> {
    let limits = Limits::default();
    let read = |path: &Path, page: Option<u32>| {
        let bytes = context::read_limited(path, limits.max_bytes)?;
        let shown = context::safe_path(path);
        let why = |e: Error| format!("{shown}: {}", tegas_compare::scan_words(&e));
        let late = |late| format!("{shown}: {late}");
        let (bytes, pages) = counted(bytes, limits).map_err(late)?;
        let pages = pages.map_err(why)?;
        let pdf = original.pdf.clone();
        let time = PER_PAGE * u32::try_from(pages.max(1)).unwrap_or(1);
        within(time, move || {
            let options = Options {
                limits,
                page,
                only: None,
            };
            compare(&pdf, &bytes, &options)
        })
        .map_err(late)?
        .map(|r| r.pages)
        .map_err(why)
    };
    let mut files = Vec::new();
    for path in &args.scans {
        files.push(read(path, None)?);
    }
    // Pages without a code take the number of --page, or for a document
    // without page codes their place, if every page of it was scanned.
    let total: usize = files.iter().map(Vec::len).sum();
    let first = tegas_compare::first_page(args.page, original, total);
    let mut out = Vec::new();
    let mut before = 0u32;
    for (file, (path, mut pages)) in args.scans.iter().zip(files).enumerate() {
        let number = first.map(|n| n.saturating_add(before));
        if number.is_some() && pages.iter().any(|p| p.status == Status::NoPage) {
            pages = read(path, number)?;
        }
        before = before.saturating_add(pages.len() as u32);
        for (in_file, mut page) in pages.into_iter().enumerate() {
            tegas_compare::settle(&mut page, original);
            out.push(Scanned {
                file,
                in_file,
                page,
            });
        }
    }
    Ok(out)
}

/// What is reported.
struct Summary<'a> {
    original: &'a Original,
    scanned: &'a [Scanned],
    missing: &'a [u32],
}

impl Summary<'_> {
    fn text(&self, args: &Args) -> String {
        let mut out = String::from("Paper comparison: preview\n");
        let with = context::safe_path(&args.with);
        out += &match self.original.source {
            "made-again" => format!(
                "Compared with: {with}. Its PDF was made again from its source and is the one in the file.\n"
            ),
            "not-checked" => format!(
                "Compared with: the PDF stored in {with}. It was NOT checked against its source. See `tegas verify`.\n"
            ),
            _ => format!("Compared with: {with}. Nothing vouches for this PDF.\n"),
        };
        if let Some(line) = &self.original.signatures {
            out += &format!("Signatures (preview): {line}.\n");
        }
        for page in &self.original.left_out {
            out += &format!(
                "Page {page} of the PDF has no page code, such as a signature page. It was not compared.\n"
            );
        }
        out.push('\n');
        let of = self.original.pages;
        for s in self.scanned {
            let mut from = context::safe_path(&args.scans[s.file]);
            if self
                .scanned
                .iter()
                .any(|o| o.file == s.file && o.in_file > 0)
            {
                from += &format!(", page {} of it", s.in_file + 1);
            }
            let p = &s.page;
            let page = p.page.map(|n| {
                let count = self
                    .scanned
                    .iter()
                    .filter(|o| o.page.page == Some(n))
                    .count();
                let found = match count {
                    1 => "found".to_string(),
                    2 => "twice".to_string(),
                    n => format!("{n} times"),
                };
                format!("page {n}/{of}: {found}")
            });
            out += &match (p.status, page) {
                (Status::NotPictures, _) => format!(
                    "{from}: a PDF page that holds more than pictures, or more than one picture, not compared. Look at it, or save the scan as PNG or JPEG\n"
                ),
                (Status::BadCode, _) => format!(
                    "{from}: a page code that is not valid, or two that differ, not compared. Look at this page\n"
                ),
                (Status::Foreign, _) => {
                    format!("{from}: a page of another document or version, not compared\n")
                }
                (_, None) => format!(
                    "{from}: no page code was read, not compared. Give its page with --page N\n"
                ),
                (Status::NotMatched, Some(page)) => {
                    format!("{page} ({from}), could not be laid over the original, not checked\n")
                }
                (Status::DoesNotMatch, Some(page)) => {
                    format!("{page} ({from}), the print does not match the original. Check the whole page\n")
                }
                (Status::TooCoarse, Some(page)) => {
                    format!("{page} ({from}), under 150 dpi, not checked\n")
                }
                (status, Some(page)) => {
                    let mut line = format!("{page} ({from})");
                    if p.regions.is_empty() {
                        line += ", nothing found";
                    }
                    if status == Status::ComparedCoarse {
                        line += ", under 250 dpi so small marks can be missed";
                    }
                    line + "\n"
                }
            };
            // Only a page that was compared has an edge that was not.
            if p.edge_mm > 0.0 {
                out += &format!(
                    "  the outer {:.0} mm of the sheet: not checked\n",
                    p.edge_mm
                );
                if !p.identity_checked {
                    out += "  identity not checked: the scan and the original do not both have a readable page code\n";
                }
            }
            for r in &p.regions {
                out += &format!(
                    "  {}: {:.0} x {:.0} mm, {:.0} mm from the left, {:.0} mm from the top\n",
                    kind_name(r.kind).1,
                    r.width,
                    r.height,
                    r.x,
                    r.y
                );
            }
        }
        for n in self.missing {
            out += &format!("page {n}/{of}: missing\n");
        }
        let list = |pages: &[u32]| {
            pages
                .iter()
                .map(u32::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        };
        if !self.missing.is_empty() {
            out += &format!("Missing pages: {}\n", list(self.missing));
        }
        if let Some(folder) = &args.output {
            out += &format!(
                "\nMarked pictures and report.json are in {}\n",
                context::safe_path(folder)
            );
        } else {
            out += "\nTo save the pictures that this answer covers, give --output DIR.\n";
        }
        out + "\n" + NOTE + "\n"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_comparison_that_takes_too_long_is_given_up() {
        assert_eq!(within(Duration::from_secs(30), || 7), Ok(7));
        let (_hold, never) = mpsc::channel::<()>();
        let late = within(Duration::from_millis(50), move || never.recv().is_ok());
        assert_eq!(late, Err("took too long. Nothing was compared"));
    }
}
