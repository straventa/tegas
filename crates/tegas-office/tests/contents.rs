//! The contents list (SPEC 4) in Word.

use tegas_office::*;

const SOURCE: &str = "---\nformat: 1\nprofile: blank@1.0\ntitle: A\nlang: id\ncontents: 3\n---\n\n## Scope\n\nText.\n\n### Run `make`\n\nText.\n\n#### Too deep\n\nText.\n";

fn parts(source: &str) -> (String, String) {
    let blank =
        |_: &str| Some(include_bytes!("../../../conformance/profiles/blank@1.0.json").to_vec());
    let options = ExportOptions {
        profiles: &blank,
        ..ExportOptions::default()
    };
    let word = export_docx(source.as_bytes(), &options).unwrap();
    let mut parts = zip::open(&word).unwrap().parts;
    let mut text = |name| String::from_utf8(parts.remove(name).unwrap()).unwrap();
    (text("word/document.xml"), text("word/styles.xml"))
}

#[test]
fn word_gets_a_filled_contents_field_without_page_numbers() {
    let (main, styles) = parts(SOURCE);
    for part in [
        "<w:docPartGallery w:val=\"Table of Contents\"/>",
        ">Daftar isi<",
        "w:fldCharType=\"begin\" w:dirty=\"true\"",
        "> TOC \\o &quot;1-2&quot; \\h \\z \\u <",
        "<w:pStyle w:val=\"TOC1\"/>",
        "<w:pStyle w:val=\"TOC2\"/>",
    ] {
        assert!(main.contains(part), "{part}: {main}");
    }
    assert_eq!(main.matches("PAGEREF _Toc").count(), 2, "{main}");
    assert_eq!(main.matches("w:name=\"_Toc").count(), 2, "{main}");
    assert!(!main.contains("TOC3"), "{main}");
    // Three fields: each begins and ends once.
    let count = |kind: &str| main.matches(&format!("w:fldCharType=\"{kind}\"")).count();
    assert_eq!((count("begin"), count("end")), (3, 3), "{main}");
    assert!(styles.contains("w:styleId=\"TOCHeading\""));

    let (main, styles) = parts(&SOURCE.replace("contents: 3\n", ""));
    assert!(!main.contains("<w:sdt>"));
    assert!(!styles.contains("TOC"));
}

/// Lines that say what no heading says must not each look at every heading.
#[test]
fn a_long_contents_list_that_matches_nothing_takes_no_quadratic_time() {
    let file = export_docx(
        SOURCE.as_bytes(),
        &ExportOptions {
            profiles: &|_| {
                Some(include_bytes!("../../../conformance/profiles/blank@1.0.json").to_vec())
            },
            ..ExportOptions::default()
        },
    )
    .unwrap();
    let mut parts: Vec<(String, Vec<u8>)> = zip::open(&file).unwrap().parts.into_iter().collect();
    let main = parts
        .iter_mut()
        .find(|p| p.0 == "word/document.xml")
        .unwrap();
    let text = String::from_utf8(main.1.clone()).unwrap();
    let paragraph = |style: &str, text: String| {
        format!(
            "<w:p><w:pPr><w:pStyle w:val=\"{style}\"/></w:pPr><w:r><w:t>{text}</w:t></w:r></w:p>"
        )
    };
    let lines: String = (0..20_000)
        .map(|i| paragraph("TOC1", format!("Line {i}")))
        .collect();
    let headings: String = (0..20_000)
        .map(|i| paragraph("Heading1", format!("Head {i}")))
        .collect();
    let at = text.find("</w:sdtContent>").unwrap();
    let mut changed = text[..at].to_string() + &lines + &text[at..];
    let end = changed.find("<w:sectPr").unwrap();
    changed.insert_str(end, &headings);
    main.1 = changed.into_bytes();
    let file = zip::write(&parts).unwrap();
    let start = std::time::Instant::now();
    let _ = import_docx(&file, &ImportOptions::default());
    let took = start.elapsed();
    assert!(took.as_secs() < 20, "{took:?}");
}
