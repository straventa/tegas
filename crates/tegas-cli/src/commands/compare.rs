//! `tegas compare`: a scan or photo of a printed document against the PDF of
//! its sealed file, or against a PDF of it. It compares pictures and judges
//! nothing else.

use std::path::{Path, PathBuf};

use tegas_core::json::Json;
use tegas_core::page_code::{base32, page_code};
use tegas_paper::{compare, Code, Kind, Limits, Options, Region, ScanPage, Status};
use tegas_seal::{Container, VerifyOptions, MAX_FINAL, MAX_SEALED};

use crate::context::{self, Format, Global, Outcome};
use crate::engine::Engine;
use crate::state::{self, now};

/// The sentence that ends every report.
const NOTE: &str = "This compares pictures. It does not say that the paper or the signatures are genuine. A person decides.";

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

/// What the paper is compared with.
struct Original {
    /// Only the pages that are compared.
    pdf: Vec<u8>,
    pages: u32,
    /// The 52 characters that the page codes of this document hold.
    hash: Option<String>,
    /// Pages of the PDF after those, without a code, such as a signature page.
    left_out: Vec<u32>,
    /// `made-again` or `not-checked` for a sealed file, `not-sealed` for a PDF.
    source: &'static str,
    signatures: Option<String>,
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

    let times = |n: u32| scanned.iter().filter(|s| s.page.page == Some(n)).count();
    let missing: Vec<u32> = (1..=original.pages).filter(|&n| times(n) == 0).collect();
    let repeated: Vec<u32> = (1..=original.pages).filter(|&n| times(n) > 1).collect();

    let wrong = scanned.iter().any(|s| {
        s.page.status == Status::Foreign || s.page.regions.iter().any(|r| r.kind == Kind::Different)
    });
    let look = !missing.is_empty()
        || !repeated.is_empty()
        || original.source == "not-checked"
        || scanned.iter().any(|s| {
            !s.page.regions.is_empty()
                || !matches!(s.page.status, Status::Compared | Status::ComparedCoarse)
        });
    let (exit, outcome) = if wrong {
        (1, Outcome::Wrong)
    } else if look {
        (3, Outcome::NotChecked)
    } else {
        (0, Outcome::Right)
    };

    // The names of the pictures, by the page of the original.
    let mut names: Vec<Option<String>> = Vec::new();
    for s in &scanned {
        let name = s
            .page
            .page
            .filter(|_| s.page.marked.is_some())
            .map(|number| {
                let mut name = format!("page-{number}.png");
                let mut copy = 1;
                while names.iter().flatten().any(|n| *n == name) {
                    copy += 1;
                    name = format!("page-{number}-{copy}.png");
                }
                name
            });
        names.push(name.filter(|_| args.output.is_some()));
    }

    let result = Summary {
        original: &original,
        scanned: &scanned,
        names: &names,
        missing: &missing,
        repeated: &repeated,
        exit,
    };
    let json = format!("{}\n", result.json(args).to_pretty());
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
        from_pdf(path, bytes)
    } else {
        from_sealed(path, &bytes, global)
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
    if !report.content_unchanged {
        return Err(format!(
            "the contents of {shown} were changed after sealing. Nothing was compared. See `tegas verify`"
        ));
    }
    let source = match report.pdf_matches_source {
        "yes" => "made-again",
        "no" => {
            return Err(format!(
                "the PDF in {shown} was not made from its source. Nothing was compared. See `tegas verify`"
            ))
        }
        _ => "not-checked",
    };
    let (signed, required) = report.signed();
    let (confirmed, logins) = report.logins();
    let failed = if report.exit_code() == 1 {
        ". `tegas verify` FAILS this file"
    } else {
        ""
    };
    let signatures = format!(
        "{signed} of {required} signers signed, {confirmed} of {logins} logins confirmed with your lists{failed}. `tegas verify` gives the full answer"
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
        .map_err(|_| format!("the PDF in {shown} cannot be read"))?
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
fn from_pdf(path: &Path, bytes: Vec<u8>) -> Result<Original, String> {
    let shown = context::safe_path(path);
    let unreadable = || format!("the PDF {shown} cannot be read");
    let read = compare(BLANK, &bytes, &Options::default()).map_err(|_| unreadable())?;
    let codes: Vec<Option<&Code>> = read.pages.iter().map(|p| p.code.as_ref()).collect();
    let mut pages = codes.len() as u32;
    let mut hash = None;
    if let Some(first) = codes.iter().flatten().next() {
        let fits = (1u32..).zip(&codes).all(|(n, code)| {
            code.is_none_or(|c| c.hash == first.hash && c.pages == first.pages && c.page == n)
        });
        if !fits || first.pages > pages {
            return Err(format!(
                "the page codes of {shown} do not belong to one whole document"
            ));
        }
        pages = first.pages;
        hash = Some(first.hash.clone());
    }
    let left_out: Vec<u32> = (pages + 1..=codes.len() as u32).collect();
    let pdf = if left_out.is_empty() {
        bytes
    } else {
        let mut document = lopdf::Document::load_mem(&bytes).map_err(|_| unreadable())?;
        document.delete_pages(&left_out);
        let mut out = Vec::new();
        document.save_to(&mut out).map_err(|_| unreadable())?;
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

/// Compares every page of every scan file.
fn scan(args: &Args, original: &Original) -> Result<Vec<Scanned>, String> {
    let limits = Limits::default();
    let read = |path: &Path, page: Option<u32>| {
        let bytes = context::read_limited(path, limits.max_bytes)?;
        compare(&original.pdf, &bytes, &Options { limits, page })
            .map(|r| r.pages)
            .map_err(|e| format!("{}: {e}", context::safe_path(path)))
    };
    let mut files = Vec::new();
    for path in &args.scans {
        files.push(read(path, None)?);
    }
    // Pages without a code take the number of --page, or for a document
    // without page codes their place, if every page of it was scanned.
    let total: usize = files.iter().map(Vec::len).sum();
    let by_order = original.hash.is_none() && total == original.pages as usize;
    let first = args.page.or(by_order.then_some(1));
    let mut out = Vec::new();
    let mut before = 0u32;
    for (file, (path, mut pages)) in args.scans.iter().zip(files).enumerate() {
        let number = first.map(|n| n.saturating_add(before));
        if number.is_some() && pages.iter().any(|p| p.status == Status::NoPage) {
            pages = read(path, number)?;
        }
        before = before.saturating_add(pages.len() as u32);
        for (in_file, mut page) in pages.into_iter().enumerate() {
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
            out.push(Scanned {
                file,
                in_file,
                page,
            });
        }
    }
    Ok(out)
}

fn status_name(status: Status) -> &'static str {
    match status {
        Status::Compared => "compared",
        Status::ComparedCoarse => "compared-coarse",
        Status::TooCoarse => "too-coarse",
        Status::Foreign => "another-document",
        Status::NoPage => "no-page-code",
        Status::NotMatched => "not-matched",
    }
}

fn kind_name(kind: Kind) -> (&'static str, &'static str) {
    match kind {
        Kind::Different => ("different", "print differs"),
        Kind::Added => ("added", "added ink"),
        Kind::Covered => ("covered", "covered, not checked"),
        Kind::Unclear => ("unclear", "unclear, not checked"),
    }
}

/// What is reported.
struct Summary<'a> {
    original: &'a Original,
    scanned: &'a [Scanned],
    names: &'a [Option<String>],
    missing: &'a [u32],
    repeated: &'a [u32],
    exit: u8,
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
                (Status::Foreign, _) => {
                    format!("{from}: a page of another document or version, not compared\n")
                }
                (_, None) => format!(
                    "{from}: no page code was read, not compared. Give its page with --page N\n"
                ),
                (Status::NotMatched, Some(page)) => {
                    format!("{page} ({from}), could not be laid over the original, not checked\n")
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
        }
        out + "\n" + NOTE + "\n"
    }

    fn json(&self, args: &Args) -> Json {
        let object = |members: Vec<(&str, Json)>| {
            Json::Object(members.into_iter().map(|(n, v)| (n.into(), v)).collect())
        };
        let numbers =
            |list: &[u32]| Json::Array(list.iter().map(|&n| Json::num(n as usize)).collect());
        let text = |v: Option<&str>| v.map_or(Json::Null, Json::str);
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
        let pages = self
            .scanned
            .iter()
            .zip(self.names)
            .map(|(s, name)| {
                let p = &s.page;
                object(vec![
                    ("file", Json::str(args.scans[s.file].display().to_string())),
                    ("page-in-file", Json::num(s.in_file + 1)),
                    ("page", p.page.map_or(Json::Null, |n| Json::num(n as usize))),
                    ("result", Json::str(status_name(p.status))),
                    (
                        "dpi",
                        p.dpi.map_or(Json::Null, |d| Json::num(d.round() as usize)),
                    ),
                    (
                        "boxes-mm",
                        Json::Array(p.regions.iter().map(region).collect()),
                    ),
                    ("picture", text(name.as_deref())),
                ])
            })
            .collect();
        object(vec![
            ("compare-version", Json::str("1")),
            ("status", Json::str("preview")),
            ("exit-code", Json::num(self.exit.into())),
            ("original", Json::str(args.with.display().to_string())),
            ("original-pdf", Json::str(self.original.source)),
            ("signatures", text(self.original.signatures.as_deref())),
            ("pages-of-original", Json::num(self.original.pages as usize)),
            ("pages-left-out", numbers(&self.original.left_out)),
            ("scanned", Json::Array(pages)),
            ("missing", numbers(self.missing)),
            ("repeated", numbers(self.repeated)),
            ("note", Json::str(NOTE)),
        ])
    }
}
