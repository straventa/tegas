//! Cases from review: content that was lost, changed or sent to the wrong
//! place.

use std::io::Write;
use std::process::{Command, Stdio};

use tegas_render::{
    append_signature_page, engine_version, glyph_problems, render_html, render_pdf, Attachments,
    RenderError, SignaturePage, Stamp,
};

#[path = "common/cases.rs"]
mod cases;
#[path = "common/outputs.rs"]
mod outputs;

use outputs::theme;

fn pdf_text(pdf: &[u8]) -> String {
    let mut child = Command::new("pdftotext")
        .args(["-raw", "-enc", "UTF-8", "-", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("pdftotext is needed for this test");
    let mut input = child.stdin.take().unwrap();
    let bytes = pdf.to_vec();
    let writer = std::thread::spawn(move || input.write_all(&bytes));
    let out = child.wait_with_output().unwrap();
    writer.join().unwrap().unwrap();
    assert!(out.status.success());
    String::from_utf8(out.stdout).unwrap()
}

fn source(body: &str) -> String {
    format!("---\nformat: 1\nprofile: blank@1.0\ntitle: A\n---\n\n{body}")
}

fn made(body: &str) -> Result<Vec<u8>, RenderError> {
    let files = Attachments::new();
    let report = cases::report(&source(body), &files);
    assert!(!report.has_errors(), "{:?}", report.diagnostics);
    render_pdf(&report, &theme(), &files, &cases::stamp())
}

fn signed(page: &SignaturePage) -> String {
    let base = made("Body.\n").unwrap();
    let out = append_signature_page(&base, page, &theme(), &cases::stamp()).unwrap();
    pdf_text(&out)
}

fn words(count: usize) -> String {
    let mut out: String = (0..count).map(|i| format!("w{i:04} ")).collect();
    out.push_str("ENDCOMMENT");
    out
}

#[test]
fn a_long_signature_comment_is_all_there() {
    for comment in [words(1500), "line\n".repeat(400) + "ENDCOMMENT"] {
        let page = SignaturePage {
            title: "Signatures".into(),
            columns: ["Name", "Email", "Decision", "Comment"]
                .map(String::from)
                .to_vec(),
            rows: vec![vec![
                "Rina Contoh".into(),
                "rina@client.example".into(),
                "sign".into(),
                comment,
            ]],
            ..SignaturePage::default()
        };
        assert!(signed(&page).contains("ENDCOMMENT"));
    }
}

#[test]
fn a_long_table_cell_in_a_document_is_all_there() {
    let body = format!(
        "| A | B | C | D | E |\n|---|---|---|---|---|\n| x | y | z | q | {} |\n",
        words(90)
    );
    assert!(pdf_text(&made(&body).unwrap()).contains("ENDCOMMENT"));
}

#[test]
fn long_words_can_be_copied_from_the_pdf() {
    let email = "rina.contoh.procurement@subsidiary.client.example";
    let hash = "0123456789abcdef".repeat(4);
    let page = SignaturePage {
        title: "Signatures".into(),
        columns: ["Name", "Email"].map(String::from).to_vec(),
        rows: vec![vec!["Rina Contoh".into(), email.into()]],
        facts: vec![("Statement SHA-256".into(), hash.clone())],
        ..SignaturePage::default()
    };
    let text = signed(&page);
    assert!(!text.contains('\u{200b}'), "{text}");
    let packed: String = text.split_whitespace().collect();
    assert!(packed.contains(email) && packed.contains(&hash), "{text}");
    let body = format!("{hash}{hash}\n\n```\n{hash}{hash}\n```\n\n`{hash}{hash}`\n");
    let text = pdf_text(&made(&body).unwrap());
    assert!(!text.contains('\u{200b}'), "{text}");
    let packed: String = text.split_whitespace().collect();
    assert_eq!(
        packed.matches(&format!("{hash}{hash}")).count(),
        3,
        "{text}"
    );
}

#[test]
fn a_section_link_goes_to_the_section() {
    let files = Attachments::new();
    let body = "## Setup\n\n- [setup]{id}\n\nSee [go](#setup).\n";
    let report = cases::report(&source(body), &files);
    assert!(report.diagnostics.is_empty(), "{:?}", report.diagnostics);
    let html = render_html(&report, &theme(), &files).unwrap();
    let heading = html
        .split("<h2><span id=\"")
        .nth(1)
        .expect("an anchor on the heading");
    let anchor = heading.split('"').next().unwrap();
    assert!(
        html.contains(&format!("<a href=\"#{anchor}\">go</a>")),
        "{html}"
    );
}

#[test]
fn a_very_big_document_is_refused() {
    let rows = "| 1 | 2 | 3 | 4 |\n".repeat(8000);
    let big = format!("| A | B | C | D |\n|---|---|---|---|\n{rows}");
    assert!(matches!(made(&big), Err(RenderError::TooLarge(_))));
    let code = format!("```\n{}```\n", "x\n".repeat(40_000));
    assert!(matches!(made(&code), Err(RenderError::TooLarge(_))));
    let text = format!("{}\n\n", "word ".repeat(200).trim_end()).repeat(600);
    assert!(matches!(made(&text), Err(RenderError::TooLarge(_))));
}

#[test]
fn a_document_without_lang_uses_the_default_locale_tag() {
    let files = Attachments::new();
    let report = cases::report(&source("[IDR 1500000]{money}\n"), &files);
    let html = render_html(&report, &theme(), &files).unwrap();
    assert!(html.contains("<html lang=\"id\">"));
    let pdf = made("[IDR 1500000]{money}\n").unwrap();
    assert!(String::from_utf8_lossy(&pdf).contains("/Lang(id)"));
}

#[test]
fn common_marks_and_currency_signs_can_be_shown() {
    let marks = "\u{2713} \u{2717} \u{2610} \u{2611} \u{20a9} \u{e3f} \u{20b1}";
    let pdf = made(&format!("{marks}\n\n`{marks}`\n\n```\n{marks}\n```\n")).unwrap();
    let text = pdf_text(&pdf);
    assert_eq!(text.matches('\u{2713}').count(), 3, "{text}");
}

#[test]
fn html_body_text_has_no_contextual_forms() {
    let files = Attachments::new();
    let report = cases::report(&source("A 10x200 board.\n"), &files);
    let html = render_html(&report, &theme(), &files).unwrap();
    let body = html
        .split("\nbody{")
        .nth(1)
        .unwrap()
        .split('}')
        .next()
        .unwrap();
    assert!(body.contains("font-variant-ligatures:none"), "{body}");
}

#[test]
fn formulas_are_mathml_with_their_source_and_the_font() {
    let files = Attachments::new();
    let body = "Small [`a<b & c`]{math}.\n";
    let wrong = cases::report(&source(body), &files);
    assert!(wrong.has_errors(), "`&` is only for environments");
    let body = "[`\\text{a<b \\& c} - \\mathbb{R}`]{math:block}\n";
    let html = render_html(&cases::report(&source(body), &files), &theme(), &files).unwrap();
    assert!(
        html.contains(
            "<math display=\"block\"><semantics><mrow><mtext>a&lt;b &amp; c</mtext><mo>−</mo><mrow><mi mathvariant=\"normal\">ℝ</mi></mrow></mrow>\
             <annotation encoding=\"application/x-tex\">\\text{a&lt;b \\&amp; c} - \\mathbb{R}</annotation></semantics></math>"
        ),
        "{html}"
    );
    assert!(html.contains("font-family:\"Libertinus Math\";font-style"));
    let plain = render_html(&cases::report(&source("Text.\n"), &files), &theme(), &files).unwrap();
    assert!(!plain.contains("Libertinus"), "no font without a formula");
}

#[test]
fn a_formula_wider_than_the_page_is_refused() {
    let files = Attachments::new();
    let long = "x+".repeat(200);
    for body in [
        format!("[`{long}x`]{{math:block}}\n"),
        format!("See [`{long}x`]{{math}}.\n"),
        format!("- [`{long}x`]{{math:block}}\n"),
    ] {
        let report = cases::report(&source(&body), &files);
        let error = render_pdf(&report, &theme(), &files, &cases::stamp()).unwrap_err();
        assert!(
            matches!(&error, RenderError::DoesNotFit(why) if why.contains("formula")),
            "{error}"
        );
    }
}

/// The outputs that stand for the page layout: every sample, a signature page,
/// a wide table, a long title and a long comment.
fn layout_hash() -> String {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    let mut add = |bytes: &[u8]| hash.update(Sha256::digest(bytes));
    for index in 0..outputs::COUNT {
        let bytes = outputs::output(index).unwrap();
        if bytes.starts_with(b"%PDF-") {
            add(&bytes);
        }
    }
    let head: String = (0..10).map(|i| format!(" C{i} {{money}} |")).collect();
    let row = " IDR 1250000000 |".repeat(10);
    let body = format!(
        "|{head}\n|{}\n|{row}\n\n{}\n\n\u{2713} {}\n",
        "---|".repeat(10),
        "[IDR 1500000]{money} on [2026-12-24]{date}, [true]{bool}.",
        "x".repeat(200),
    );
    add(&made(&body).unwrap());
    let title = "Long title ".repeat(40);
    let page = SignaturePage {
        title: title.trim_end().into(),
        columns: vec!["Comment".into()],
        rows: vec![vec![words(1500)]],
        ..SignaturePage::default()
    };
    let base = made("Body.\n").unwrap();
    add(&append_signature_page(&base, &page, &theme(), &cases::stamp()).unwrap());
    hash.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// `engine_version` must change when the same input gives other PDF bytes, as
/// `verify` rebuilds a PDF with the engine the statement names.
#[test]
fn golden_pdf_layout() {
    let version = engine_version();
    let layout = version
        .split("; ")
        .find_map(|part| part.strip_prefix("layout "))
        .unwrap();
    let now = format!("{layout}\n{}\n", layout_hash());
    let recorded = include_str!("golden/layout.txt");
    // After a change to the layout, raise `LAYOUT`, then run
    // `TEGAS_BLESS=1 cargo test -p tegas-render`.
    //
    // A new or edited sample also changes the hash, though the engine lays out
    // the same input as before. Do not raise `LAYOUT` for that, as it changes
    // `engine_version`. TEGAS_BLESS refuses to write then, so put the new hash
    // by hand on line 2 of `golden/layout.txt`. The failed test prints it as
    // `left`. First check that it is the same on every system, and that the
    // PDFs of the samples you did not touch are unchanged: compare the
    // `SHA256SUMS` of the "PDF bytes" jobs before and after.
    if std::env::var_os("TEGAS_BLESS").is_some() {
        let same_layout = recorded.lines().next() == now.lines().next();
        assert!(
            !same_layout || recorded == now,
            "raise `LAYOUT` in lib.rs first"
        );
        std::fs::write(
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/layout.txt"),
            &now,
        )
        .unwrap();
        return;
    }
    assert_eq!(
        now, recorded,
        "the PDF bytes changed: raise `LAYOUT` in lib.rs, then bless"
    );
}

#[test]
fn a_span_stays_on_one_line() {
    // Without `lang` the span is shown as `45 hari`. Each paragraph starts a
    // little further along, so that in some of them the span meets the end of the line.
    let body: String = (1..=60)
        .map(|i| format!("{}[45 days]{{span}} more.\n\n", "i ".repeat(i + 30)))
        .collect();
    let text = pdf_text(&made(&body).unwrap());
    assert_eq!(text.matches("45 hari").count(), 60, "{text}");

    let files = Attachments::new();
    let report = cases::report(&source("In [45 days]{span}.\n"), &files);
    let html = render_html(&report, &theme(), &files).unwrap();
    assert!(
        html.contains("<span class=\"keep\">45 hari</span>"),
        "{html}"
    );
}

#[test]
fn the_pictures_of_a_document_have_at_most_220_million_pixels() {
    // Only the header of each picture says how big it is.
    let claims = |width: u32, height: u32| {
        let mut png = cases::png(1, 1);
        png[16..20].copy_from_slice(&width.to_be_bytes());
        png[20..24].copy_from_slice(&height.to_be_bytes());
        png
    };
    // Every second picture is in a note, where it counts the same.
    let body: String = (0..7)
        .map(|i| format!("{}![A]({i}.png)\n\n", if i % 2 == 0 { "" } else { "> " }))
        .collect();
    let too_large = |last: u32| {
        let files: Attachments = (0..7)
            .map(|i| {
                let png = claims(6000, if i < 6 { 6000 } else { last });
                (format!("{i}.png"), png)
            })
            .collect();
        let report = cases::report(&source(body.trim_end()), &files);
        let made = render_pdf(&report, &theme(), &files, &cases::stamp());
        matches!(made, Err(RenderError::TooLarge(why)) if why.contains("220 million"))
    };
    // 6 times 36 million, and 4 million or one row more.
    assert!(!too_large(666));
    assert!(too_large(667));
}

fn has_maths_font(pdf: &[u8]) -> bool {
    String::from_utf8_lossy(pdf).contains("LibertinusMath")
}

#[test]
fn the_maths_font_gives_the_characters_that_no_other_font_has() {
    let body = "## A \u{2460}\n\n\u{2460} \u{2776}\n\n| \u{2460} |\n|---|\n| \u{2460} |\n";
    let text = source(body).replace("title: A", "title: A \u{2460}");
    let files = Attachments::new();
    let report = cases::report(&text, &files);
    assert!(!report.has_errors(), "{:?}", report.diagnostics);
    let pdf = render_pdf(&report, &theme(), &files, &cases::stamp()).unwrap();
    assert!(has_maths_font(&pdf));
    assert!(pdf_text(&pdf).contains('\u{2776}'));

    let page = SignaturePage {
        title: "\u{2460}".into(),
        ..SignaturePage::default()
    };
    assert!(signed(&page).contains('\u{2460}'));
}

/// No font holds these letters, but the shaper builds them, so the document
/// prints as before and takes no other font.
#[test]
fn a_letter_built_from_marks_takes_no_other_font() {
    let pdf = made("\u{1fa} \u{1e14} \u{1e7b}\n").unwrap();
    assert!(!has_maths_font(&pdf));
    assert!(!has_maths_font(&made("Body.\n").unwrap()));
}

#[test]
fn a_character_that_no_font_has_is_named_with_its_place() {
    // After an escape, with CRLF line ends and a letter that is not in NFC.
    let body = "e\u{301} \\* \u{4e2d}\n\n\u{1fa} \u{1f600} \u{4e2d}\n";
    let text = format!("\u{feff}{}", source(body).replace('\n', "\r\n"));
    let files = Attachments::new();
    let report = cases::report(&text, &files);
    assert!(!report.has_errors(), "{:?}", report.diagnostics);
    let error = render_pdf(&report, &theme(), &files, &cases::stamp()).unwrap_err();
    let RenderError::NoGlyph(missing) = &error else {
        panic!("{error}");
    };
    assert_eq!(missing, &['\u{4e2d}', '\u{1f600}']);
    assert!(error.to_string().contains("U+4E2D, U+1F600"), "{error}");
    let places: Vec<_> = glyph_problems(text.as_bytes(), missing)
        .into_iter()
        .map(|(at, what)| (at.map(|p| (p.line, p.column)), what))
        .collect();
    assert_eq!(places[0].0, Some((7, 6)), "{places:?}");
    assert_eq!(places[1].0, Some((9, 3)), "{places:?}");
    assert!(places[0].1.contains("U+4E2D. Change it"), "{places:?}");

    // A character of a label or a theme is not in the source.
    let other = glyph_problems(b"Body.\n", &['\u{4e2d}']);
    assert_eq!(other[0].0, None);
    assert!(
        other[0].1.starts_with("The profile or theme uses"),
        "{other:?}"
    );
}

/// Each character would cost a compile of its own, and only 10 are reported.
#[test]
fn many_characters_that_no_font_has_give_ten_names() {
    let chars: Vec<char> = (0..3000)
        .map(|i| char::from_u32(0x4e00 + i).unwrap())
        .collect();
    let body: Vec<String> = chars.chunks(100).map(String::from_iter).collect();
    let text = source(&(body.join("\n\n") + "\n"));
    let files = Attachments::new();
    let report = cases::report(&text, &files);
    let error = render_pdf(&report, &theme(), &files, &cases::stamp()).unwrap_err();
    let RenderError::NoGlyph(missing) = &error else {
        panic!("{error}");
    };
    assert_eq!(missing, &chars[..10]);
    assert_eq!(glyph_problems(text.as_bytes(), &chars).len(), 10);
}
