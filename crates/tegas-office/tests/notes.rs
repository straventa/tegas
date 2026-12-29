//! Notes (SPEC 5.8), in Word.

use tegas_office::*;

const SOURCE: &str =
    "---\nformat: 1\nprofile: blank@1.0\ntitle: A\n---\n\n> **Note.** One.\n>\n> - Two\n\nAfter.\n";

#[test]
fn word_puts_a_note_in_a_table_of_one_cell() {
    let blank =
        |_: &str| Some(include_bytes!("../../../conformance/profiles/blank@1.0.json").to_vec());
    let options = ExportOptions {
        profiles: &blank,
        ..ExportOptions::default()
    };
    let word = export_docx(SOURCE.as_bytes(), &options).unwrap();
    let parts = zip::open(&word).unwrap().parts;
    let main = String::from_utf8(parts["word/document.xml"].clone()).unwrap();
    let start = main.find("<w:tblCaption w:val=\"tegas-note\"/>").unwrap();
    let note = &main[start..start + main[start..].find("</w:tbl>").unwrap()];
    assert_eq!(note.matches("<w:tc>").count(), 1, "{note}");
    assert!(!note.contains("cantSplit"), "{note}");
    for part in ["Note.", "One.", "Two", "<w:numPr>"] {
        assert!(note.contains(part), "{part} in {note}");
    }
    assert!(!note.contains("After."), "{note}");
}
