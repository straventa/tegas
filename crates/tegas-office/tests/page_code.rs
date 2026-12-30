//! `page-code: yes` (SPEC 4) is for a PDF only: Word and Excel leave it out.

use tegas_office::*;

/// Only a table, so that Excel takes all of it.
const SOURCE: &str = "---\nformat: 1\nprofile: blank@1.0\ntitle: A\npage-code: yes\n---\n\n## Items\n\n| Item | Note |\n|---|---|\n| Laptop | Charger |\n";

#[test]
fn the_key_leaves_word_and_excel_unchanged() {
    let blank =
        |_: &str| Some(include_bytes!("../../../conformance/profiles/blank@1.0.json").to_vec());
    let options = ExportOptions {
        profiles: &blank,
        ..ExportOptions::default()
    };
    // Word names its bookmarks after the lines of the source, so a blank line
    // takes the place of the key.
    let plain = SOURCE.replace("page-code: yes\n---\n", "---\n\n");
    assert!(!plain.contains("page-code"));
    for export in [export_docx, export_xlsx] {
        let keyed = export(SOURCE.as_bytes(), &options).unwrap();
        assert_eq!(keyed, export(plain.as_bytes(), &options).unwrap());
    }
}
