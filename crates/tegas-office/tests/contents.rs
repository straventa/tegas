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
