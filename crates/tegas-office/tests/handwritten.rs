//! Places to fill with a pen, in Word and Excel.

use tegas_office::*;

const SOURCE: &str = "---\nformat: 1\nprofile: blank@1.0\ntitle: A\n---\n\n| Party {text} | Signature {handwritten} | Date {handwritten} |\n|--------------|-------------------------|--------------------|\n| Client       |                         |                    |\n| Vendor       |                         |                    |\n";

#[test]
fn word_makes_room_to_write_and_gives_the_source_back() {
    let blank =
        |_: &str| Some(include_bytes!("../../../conformance/profiles/blank@1.0.json").to_vec());
    let options = ExportOptions {
        profiles: &blank,
        embed_source: true,
        tables_only: true,
        ..ExportOptions::default()
    };
    let word = export_docx(SOURCE.as_bytes(), &options).unwrap();
    let parts = zip::open(&word).unwrap().parts;
    let main = String::from_utf8(parts["word/document.xml"].clone()).unwrap();
    let height = "<w:trHeight w:val=\"1417\" w:hRule=\"atLeast\"/>";
    assert_eq!(main.matches(height).count(), 2, "{main}");
    assert_eq!(main.matches("<w:tcBorders>").count(), 4, "{main}");
    let widths: Vec<u64> = main
        .split("<w:gridCol w:w=\"")
        .skip(1)
        .map(|rest| rest.split('"').next().unwrap().parse().unwrap())
        .collect();
    assert!(
        widths[widths.len() - 2..].iter().all(|w| *w >= 2268),
        "{widths:?}"
    );

    let import = import_docx(&word, &ImportOptions::default()).unwrap();
    assert!(
        matches!(import.source, EmbeddedSource::Match { .. }),
        "{:?}",
        import.source
    );
    let excel = export_xlsx(SOURCE.as_bytes(), &options).unwrap();
    let import = import_xlsx(&excel, &ImportOptions::default()).unwrap();
    assert!(
        matches!(import.source, EmbeddedSource::Match { .. }),
        "{:?}",
        import.source
    );
}
