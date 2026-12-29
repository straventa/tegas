//! The words and the titles of a profile, in Word and Excel.

use tegas_office::*;

const PROFILE: &str = r#"{"profile-format": 2, "rule-set": 1, "name": "goods", "version": "1.0",
  "title": "Goods", "untagged-total": "error",
  "fields": {"state": "enum:state"}, "enums": {"state": ["good", "damaged"]},
  "titles": {"en": "Goods note"},
  "words": {"en": {"state": {"good": "Fine", "damaged": "Broken"}}},
  "rules": []}"#;

const SOURCE: &str = "---\nformat: 1\nprofile: goods@1.0\ntitle: A\nlang: en\nstate: good\n---\n\nIt is [damaged]{enum:state}.\n\n| State {enum:state} |\n|--------------------|\n| damaged            |\n";

#[test]
fn word_and_excel_show_the_words_and_word_shows_the_profile_line() {
    let profiles = |_: &str| Some(PROFILE.as_bytes().to_vec());
    let options = ExportOptions {
        profiles: &profiles,
        tables_only: true,
        ..ExportOptions::default()
    };
    let part = |file: &[u8], name: &str| {
        String::from_utf8(zip::open(file).unwrap().parts[name].clone()).unwrap()
    };
    let word = export_docx(SOURCE.as_bytes(), &options).unwrap();
    let main = part(&word, "word/document.xml");
    for shown in ["Fine (good)", "Broken (damaged)", "Goods note (goods@1.0)"] {
        assert!(main.contains(shown), "{shown}\n{main}");
    }
    let excel = export_xlsx(SOURCE.as_bytes(), &options).unwrap();
    let sheet = part(&excel, "xl/worksheets/sheet1.xml");
    assert!(sheet.contains("Broken (damaged)"), "{sheet}");

    // The profile line alone is no other content that Excel would lose.
    let only_table = "---\nformat: 1\nprofile: goods@1.0\ntitle: A\n---\n\n| A |\n|---|\n| b |\n";
    let options = ExportOptions {
        profiles: &profiles,
        ..ExportOptions::default()
    };
    export_xlsx(only_table.as_bytes(), &options).unwrap();
}
