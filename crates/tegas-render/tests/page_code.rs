//! `page-code: yes`: a code and a QR code on every page of a PDF (SPEC 4).

use std::process::Command;

use tegas_core::page_code::{page_code, payload, printed};
use tegas_render::{
    render_html, render_latex, render_markdown, render_pdf, Attachments, RenderError,
    SignaturePage, Stamp,
};
use tegas_theme::{Theme, BUILTIN_THEMES, DEFAULT_THEME};

#[path = "common/cases.rs"]
mod cases;

/// A document of a few pages with a long title, made up.
fn source(key: &str) -> String {
    let title = "Handover record for the laptops and screens of the second floor of the library";
    let mut out = format!("---\nformat: 1\nprofile: blank@1.0\ntitle: {title}\n{key}---\n\n");
    for part in 1..=6 {
        out += &format!("## Part {part}\n\n");
        out += &"The office hands over each item in the list and the library checks it. ".repeat(6);
        out += "\n\n| Item | Note |\n|---|---|\n| Laptop | Charger in the bag |\n| Screen | No marks |\n\n";
    }
    out
}

/// A built-in theme on a paper size, with other side margins or another footer
/// size if given. A released theme cannot be edited, so a changed one gets a
/// name of its own.
fn changed_theme(
    id: &str,
    size: &str,
    sides: Option<&str>,
    footer: Option<&str>,
) -> (String, Theme, Vec<u8>) {
    let (_, bytes) = BUILTIN_THEMES.iter().find(|(i, _)| *i == id).unwrap();
    let mut text = std::str::from_utf8(bytes).unwrap().to_string();
    let mut id = id.to_string();
    if size != "A4" || sides.is_some() || footer.is_some() {
        let name = id.split_once('@').unwrap().0.to_string();
        let new = format!("{name}-changed");
        text = text
            .replace("\"size\": \"A4\"", &format!("\"size\": \"{size}\""))
            .replace(
                &format!("\"name\": \"{name}\""),
                &format!("\"name\": \"{new}\""),
            );
        if let Some(sides) = sides {
            for side in ["left", "right"] {
                let key = format!("\"{side}\": \"");
                let start = text.find(&key).unwrap() + key.len();
                let end = start + text[start..].find('"').unwrap();
                text.replace_range(start..end, sides);
            }
        }
        // None of the themes used with a footer size has one of its own.
        if let Some(footer) = footer {
            assert!(!text.contains("\"footer\": \"1") && !text.contains("\"footer\": \"8"));
            text = text.replace(
                "\"headings\": [",
                &format!("\"footer\": \"{footer}\", \"headings\": ["),
            );
        }
        id = format!("{new}@1.0");
    }
    let theme = Theme::parse(&id, text.as_bytes()).unwrap();
    (id, theme, text.into_bytes())
}

/// A table of 8 columns, each with a word of `letters` letters.
fn wide(letters: usize) -> String {
    let word = "n".repeat(letters);
    let head: String = (1..=8).map(|i| format!(" C{i} |")).collect();
    let row = format!(" {word} |").repeat(8);
    format!("## Wide\n\n|{head}\n|{}\n|{row}\n", "---|".repeat(8))
}

fn theme(id: &str, size: &str) -> (String, Theme, Vec<u8>) {
    changed_theme(id, size, None, None)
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

/// One page of a PDF, read from its picture at 400 dpi.
struct Page {
    /// The width and height in points.
    size: (f64, f64),
    /// The text of each QR code, and the box of its modules in points.
    codes: Vec<(String, [f64; 4])>,
}

/// Every page, read from the pictures of the pages.
fn scanned(pdf: &[u8], name: &str) -> Vec<Page> {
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
            // Only the footer, as a phone close to the code would see it: 80 mm
            // at the foot of the page. This reader misses some codes on a
            // whole page.
            let top = height - 1260;
            let mut image =
                rqrr::PreparedImage::prepare_from_greyscale(width, height - top, |x, y| {
                    pixels[(y + top) * width + x]
                });
            let points = |pixel: usize| pixel as f64 * 72.0 / 400.0;
            let codes = image
                .detect_grids()
                .iter()
                .map(|grid| {
                    let x = grid.bounds.map(|p| p.x as usize);
                    let y = grid.bounds.map(|p| p.y as usize + top);
                    let area = [
                        points(*x.iter().min().unwrap()),
                        points(*y.iter().min().unwrap()),
                        points(*x.iter().max().unwrap()),
                        points(*y.iter().max().unwrap()),
                    ];
                    (grid.decode().unwrap().1, area)
                })
                .collect();
            Page {
                size: (points(width), points(height)),
                codes,
            }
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
            // The longest words that still give a PDF need a landscape page.
            let (hash, made) = (8..=if size == "A4" { 24 } else { 16 })
                .rev()
                .find_map(|letters| {
                    let text = source("page-code: yes\n") + &wide(letters);
                    let stamp = stamp_of(&text, &name, &bytes);
                    let report = cases::report(&text, &Attachments::new());
                    let made = render_pdf(&report, &theme, &Attachments::new(), &stamp);
                    Some((stamp.page_code.unwrap(), made.ok()?))
                })
                .unwrap_or_else(|| panic!("{id} {size}: no PDF"));
            let found = scanned(&made, &format!("{size}-{id}"));
            assert!(found.len() > 1, "{id} {size}");
            let all = found.len();
            assert!(
                found.iter().any(|page| page.size.0 > page.size.1),
                "{id} {size}: no landscape page"
            );
            for (at, page) in found.into_iter().enumerate() {
                let texts: Vec<_> = page.codes.into_iter().map(|c| c.0).collect();
                assert_eq!(texts, [payload(&hash, at + 1, all)], "{id} {size}");
            }
        }
    }
}

/// The page of each place where the printed code shows, and its box in points.
fn words(pdf: &[u8], code: &str, name: &str) -> Vec<(usize, [f64; 4])> {
    let file = std::env::temp_dir().join(format!("tegas-words-{}-{name}.pdf", std::process::id()));
    std::fs::write(&file, pdf).unwrap();
    let out = Command::new("pdftotext")
        .arg("-bbox")
        .arg(&file)
        .arg("-")
        .output()
        .expect("pdftotext is needed for this test");
    std::fs::remove_file(&file).unwrap();
    let text = String::from_utf8(out.stdout).unwrap();
    let mut page = 0;
    let mut found = Vec::new();
    for line in text.lines() {
        if line.contains("<page ") {
            page += 1;
        } else if line.contains(&format!(">{code}</word>")) {
            let at = |key: &str| {
                let rest = line.split_once(&format!("{key}=\"")).unwrap().1;
                rest.split_once('"').unwrap().0.parse::<f64>().unwrap()
            };
            found.push((page, [at("xMin"), at("yMin"), at("xMax"), at("yMax")]));
        }
    }
    found
}

/// Side margins of 50 mm on A5 and very large footer sizes leave the QR code and
/// the printed code on the page, apart from each other.
#[test]
fn a_narrow_page_or_a_large_footer_keeps_both_codes_whole() {
    let text = source("page-code: yes\n");
    // A split, a centered and a ruled footer.
    for id in ["straventa@1.0", "formal@1.0", "form@1.0"] {
        for (at, (size, sides, footer)) in [
            ("A5", Some("50 mm"), None),
            ("A4", None, Some("24 pt")),
            ("A4", None, Some("72 pt")),
            ("A5", Some("50 mm"), Some("72 pt")),
        ]
        .into_iter()
        .enumerate()
        {
            let case = format!("{id} {size} {sides:?} {footer:?}");
            let (name, theme, bytes) = changed_theme(id, size, sides, footer);
            let stamp = stamp_of(&text, &name, &bytes);
            let hash = stamp.page_code.unwrap();
            let made = pdf(&text, &theme, &stamp);
            let tag = format!("narrow-{id}-{at}");
            let pages = scanned(&made, &tag);
            let words = words(&made, &printed(&hash), &tag);
            assert_eq!(words.len(), pages.len(), "{case}");
            for (number, (page, (on, word))) in pages.iter().zip(&words).enumerate() {
                assert_eq!(*on, number + 1, "{case}");
                let [code] = &page.codes[..] else {
                    panic!("{case} page {on}: the QR code is not read");
                };
                assert_eq!(code.0, payload(&hash, *on, pages.len()), "{case}");
                // The quiet zone is 2 mm around the modules.
                let zone = 2.0 * 72.0 / 25.4;
                let [left, top, right, bottom] = code.1;
                let square = [left - zone, top - zone, right + zone, bottom + zone];
                for area in [square, *word] {
                    let inside = area[0] >= 0.0
                        && area[1] >= 0.0
                        && area[2] <= page.size.0
                        && area[3] <= page.size.1;
                    assert!(inside, "{case} page {on}: {area:?} is off the page");
                }
                let apart = word[2] <= square[0]
                    || word[0] >= square[2]
                    || word[3] <= square[1]
                    || word[1] >= square[3];
                assert!(apart, "{case} page {on}: {word:?} is over {square:?}");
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
    assert_eq!(
        render_latex(&report, &theme, &files).unwrap().tex,
        render_latex(&without, &theme, &files).unwrap().tex
    );
    // No PDF without the code that the document asks for.
    let refused = render_pdf(&report, &theme, &files, &cases::stamp());
    assert!(
        matches!(refused, Err(RenderError::BadInput(why)) if why.contains("page code")),
        "{refused:?}"
    );
}

#[test]
fn a_missing_file_or_an_own_field_gives_no_code() {
    // A profile that declares the key takes it over.
    let own =
        "---\nformat: 1\nprofile: page-code-field@1.0\ntitle: A\npage-code: yes\n---\n\nText.\n";
    let profile = |_: &str| {
        Some(include_bytes!("../../../conformance/profiles/page-code-field@1.0.json").to_vec())
    };
    let report = tegas_core::check(
        own.as_bytes(),
        &tegas_core::Options {
            profiles: &profile,
            attachments: &[],
            baseline: None,
        },
    );
    let hash = page_code(
        own.as_bytes(),
        &report,
        &profile,
        DEFAULT_THEME,
        b"theme",
        &Attachments::new(),
    );
    assert_eq!(hash, None);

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
