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

/// The Word file of `SOURCE` with more in its contents list, more at its end
/// and more relationships.
fn word_with(lines: &str, end: &str, relations: &str) -> Vec<u8> {
    let blank =
        |_: &str| Some(include_bytes!("../../../conformance/profiles/blank@1.0.json").to_vec());
    let options = ExportOptions {
        profiles: &blank,
        ..ExportOptions::default()
    };
    let file = export_docx(SOURCE.as_bytes(), &options).unwrap();
    let mut parts: Vec<(String, Vec<u8>)> = zip::open(&file).unwrap().parts.into_iter().collect();
    let mut insert = |part: &str, before: &str, new: &str| {
        let part = parts.iter_mut().find(|p| p.0 == part).unwrap();
        let mut text = String::from_utf8(part.1.clone()).unwrap();
        text.insert_str(text.find(before).unwrap(), new);
        part.1 = text.into_bytes();
    };
    insert("word/document.xml", "</w:sdtContent>", lines);
    insert("word/document.xml", "<w:sectPr", end);
    insert(
        "word/_rels/document.xml.rels",
        "</Relationships>",
        relations,
    );
    zip::write(&parts).unwrap()
}

fn paragraph(style: &str, content: &str) -> String {
    format!("<w:p><w:pPr><w:pStyle w:val=\"{style}\"/></w:pPr>{content}</w:p>")
}

fn assert_quick(file: &[u8]) -> Result<Import, OfficeError> {
    let start = std::time::Instant::now();
    let draft = import_docx(file, &ImportOptions::default());
    let took = start.elapsed();
    assert!(took.as_secs() < 20, "{took:?}");
    draft
}

/// Lines that say what no heading says must not each look at every heading.
#[test]
fn a_long_contents_list_that_matches_nothing_takes_no_quadratic_time() {
    let many = |style: &str, word: &str| -> String {
        (0..20_000)
            .map(|i| paragraph(style, &format!("<w:r><w:t>{word} {i}</w:t></w:r>")))
            .collect()
    };
    let _ = assert_quick(&word_with(
        &many("TOC1", "Line"),
        &many("Heading1", "Head"),
        "",
    ));
}

/// The links of a line must not each look at every link of its heading.
#[test]
fn a_contents_line_with_many_links_takes_no_quadratic_time() {
    let links: String = (0..100_000)
        .map(|i| format!("<w:hyperlink r:id=\"x{i}\"><w:r><w:t>a</w:t></w:r></w:hyperlink>"))
        .collect();
    let relations: String = (0..100_000)
        .map(|i| {
            format!(
                "<Relationship Id=\"x{i}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink\" Target=\"https://a.example/{i}\" TargetMode=\"External\"/>"
            )
        })
        .collect();
    let file = word_with(
        &paragraph("TOC1", &links),
        &paragraph("Heading1", &links),
        &relations,
    );
    let _ = assert_quick(&file);
}
