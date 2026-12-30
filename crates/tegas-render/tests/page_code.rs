//! `page-code: yes`: a code and a QR code on every page of a PDF (SPEC 4).

use std::process::Command;

use tegas_core::page_code::{page_code, payload, printed};
use tegas_render::{render_html, render_markdown, render_pdf, Attachments, SignaturePage, Stamp};
use tegas_theme::{Theme, BUILTIN_THEMES, DEFAULT_THEME};

#[path = "common/cases.rs"]
mod cases;

/// A document of a few pages with a long title, made up.
fn source(key: &str) -> String {
    let title = "Handover record for the laptops and screens of the second floor of the library";
    let mut out = format!("---\nformat: 1\nprofile: blank@1.0\ntitle: {title}\n{key}---\n\n");
    for part in 1..=14 {
        out += &format!("## Part {part}\n\n");
        out += &"The office hands over each item in the list and the library checks it. ".repeat(6);
        out += "\n\n| Item | Note |\n|---|---|\n| Laptop | Charger in the bag |\n| Screen | No marks |\n\n";
    }
    out
}

/// A built-in theme. A released theme cannot be edited, so one with another
/// paper size gets a name of its own.
fn theme(id: &str, size: &str) -> (String, Theme, Vec<u8>) {
    let (_, bytes) = BUILTIN_THEMES.iter().find(|(i, _)| *i == id).unwrap();
    let mut text = std::str::from_utf8(bytes).unwrap().to_string();
    let mut id = id.to_string();
    if size != "A4" {
        let name = id.split_once('@').unwrap().0.to_string();
        let new = format!("{name}-{}", size.to_lowercase());
        text = text
            .replace("\"size\": \"A4\"", &format!("\"size\": \"{size}\""))
            .replace(
                &format!("\"name\": \"{name}\""),
                &format!("\"name\": \"{new}\""),
            );
        id = format!("{new}@1.0");
    }
    let theme = Theme::parse(&id, text.as_bytes()).unwrap();
    (id, theme, text.into_bytes())
}

fn stamp_of(text: &str, id: &str, bytes: &[u8]) -> Stamp {
    let report = cases::report(text, &Attachments::new());
    assert!(!report.has_errors(), "{:?}", report.diagnostics);
    Stamp {
        page_code: page_code(
            text.as_bytes(),
            &report,
            &cases::profiles,
            id,
            bytes,
            &Attachments::new(),
        ),
        ..cases::stamp()
    }
}

fn pdf(text: &str, theme: &Theme, stamp: &Stamp) -> Vec<u8> {
    let report = cases::report(text, &Attachments::new());
    render_pdf(&report, theme, &Attachments::new(), stamp).unwrap()
}

/// The text of every QR code of each page, read from the pictures of the pages.
fn scanned(pdf: &[u8], name: &str) -> Vec<Vec<String>> {
    let folder =
        std::env::temp_dir().join(format!("tegas-page-code-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("in.pdf"), pdf).unwrap();
    let made = Command::new("pdftoppm")
        .args(["-gray", "-r", "400"])
        .arg(folder.join("in.pdf"))
        .arg(folder.join("page"))
        .status()
        .expect("pdftoppm is needed for this test");
    assert!(made.success());
    let mut pages: Vec<_> = std::fs::read_dir(&folder)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|e| e == "pgm"))
        .collect();
    pages.sort();
    let found = pages
        .iter()
        .map(|path| {
            let bytes = std::fs::read(path).unwrap();
            // `P5`, width and height, the largest value, then the pixels.
            let mut lines = bytes.splitn(4, |b| *b == b'\n').skip(1);
            let size = std::str::from_utf8(lines.next().unwrap()).unwrap();
            let (width, height) = size.split_once(' ').unwrap();
            let (width, height): (usize, usize) = (width.parse().unwrap(), height.parse().unwrap());
            let pixels = lines.nth(1).unwrap();
            // Only the footer, as a phone close to the code would see it: 40 mm
            // at the foot of the page at 400 dpi. This reader misses some codes at 200
            // and 300 dpi that others read.
            let top = height - 630;
            let mut image =
                rqrr::PreparedImage::prepare_from_greyscale(width, height - top, |x, y| {
                    pixels[(y + top) * width + x]
                });
            image
                .detect_grids()
                .iter()
                .map(|grid| grid.decode().unwrap().1)
                .collect()
        })
        .collect();
    std::fs::remove_dir_all(&folder).unwrap();
    found
}

#[test]
fn every_page_of_every_theme_reads_back() {
    for (id, _) in BUILTIN_THEMES {
        for size in ["A4", "A5"] {
            let (name, theme, bytes) = theme(id, size);
            let text = source("page-code: yes\n");
            let stamp = stamp_of(&text, &name, &bytes);
            let hash = stamp.page_code.unwrap();
            if let Ok(look) = std::env::var("PAPER_LOOK") {
                let name = format!("{look}/{size}-{}.pdf", &id[..id.len() - 4]);
                std::fs::write(name, pdf(&text, &theme, &stamp)).unwrap();
                continue;
            }
            let found = scanned(&pdf(&text, &theme, &stamp), &format!("{size}-{id}"));
            assert!(found.len() > 1, "{id} {size}");
            let all = found.len();
            for (at, codes) in found.into_iter().enumerate() {
                assert_eq!(codes, [payload(&hash, at + 1, all)], "{id} {size}");
            }
        }
    }
}

#[test]
fn the_printed_code_is_on_every_page() {
    let (_, theme, bytes) = theme(DEFAULT_THEME, "A4");
    let text = source("page-code: yes\n");
    let stamp = stamp_of(&text, DEFAULT_THEME, &bytes);
    let made = pdf(&text, &theme, &stamp);
    let code = printed(&stamp.page_code.unwrap());
    let pages = scanned(&made, "text").len();
    let folder = std::env::temp_dir().join(format!("tegas-page-code-{}.pdf", std::process::id()));
    std::fs::write(&folder, &made).unwrap();
    let out = Command::new("pdftotext")
        .args(["-raw"])
        .arg(&folder)
        .arg("-")
        .output()
        .expect("pdftotext is needed for this test");
    std::fs::remove_file(&folder).unwrap();
    let shown = String::from_utf8(out.stdout).unwrap();
    assert_eq!(shown.matches(&code).count(), pages, "{shown}");
    assert!(!shown.contains("page-code"), "{shown}");
}

/// Without the key a hash changes nothing, and no output shows the key.
#[test]
fn only_the_key_asks_for_a_code() {
    let (_, theme, bytes) = theme(DEFAULT_THEME, "A4");
    let plain = source("");
    let none = cases::stamp();
    let some = Stamp {
        page_code: Some([7; 32]),
        ..cases::stamp()
    };
    assert!(stamp_of(&plain, DEFAULT_THEME, &bytes).page_code.is_none());
    assert_eq!(pdf(&plain, &theme, &none), pdf(&plain, &theme, &some));

    let keyed = source("page-code: yes\n");
    let files = Attachments::new();
    let report = cases::report(&keyed, &files);
    let without = cases::report(&plain, &files);
    assert_eq!(
        render_html(&report, &theme, &files).unwrap(),
        render_html(&without, &theme, &files).unwrap()
    );
    assert_eq!(
        render_markdown(&report, &theme).unwrap(),
        render_markdown(&without, &theme).unwrap()
    );
}

#[test]
fn a_missing_file_gives_no_code() {
    let text = source("page-code: yes\n") + "![Gate](gate.png)\n";
    let report = cases::report(&text, &Attachments::new());
    let hash = page_code(
        text.as_bytes(),
        &report,
        &cases::profiles,
        DEFAULT_THEME,
        b"theme",
        &Attachments::new(),
    );
    assert_eq!(hash, None);
}

/// The longest payload fits version 4 at level Q, which holds 67 characters.
#[test]
fn the_longest_payload_fits_the_code() {
    let longest = payload(&[255; 32], 999, 999);
    assert_eq!(longest.len(), 67);
    let made = qrcodegen::QrCode::encode_segments_advanced(
        &qrcodegen::QrSegment::make_segments(&longest),
        qrcodegen::QrCodeEcc::Quartile,
        qrcodegen::Version::new(4),
        qrcodegen::Version::new(4),
        None,
        false,
    );
    assert!(made.is_ok());
}
