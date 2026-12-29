//! The text below a picture, in Word.

use tegas_office::*;

const SOURCE: &str =
    "---\nformat: 1\nprofile: blank@1.0\ntitle: A\n---\n\n- One.\n\n  ![A small square](picture.png)\n";

fn part(source: &str, name: &str) -> String {
    let blank =
        |_: &str| Some(include_bytes!("../../../conformance/profiles/blank@1.0.json").to_vec());
    let files = [(
        "picture.png".to_string(),
        include_bytes!("data/picture.png").to_vec(),
    )];
    let options = ExportOptions {
        profiles: &blank,
        files: &files,
        ..ExportOptions::default()
    };
    let word = export_docx(source.as_bytes(), &options).unwrap();
    String::from_utf8(zip::open(&word).unwrap().parts[name].clone()).unwrap()
}

#[test]
fn word_shows_the_text_of_a_picture_below_it() {
    let main = part(SOURCE, "word/document.xml");
    let caption = "<w:p><w:pPr><w:pStyle w:val=\"Caption\"/><w:ind w:left=\"720\"/></w:pPr>\
                   <w:r><w:rPr></w:rPr><w:t xml:space=\"preserve\">A small square</w:t></w:r></w:p>";
    let at = main.find(caption).expect(&main);
    let picture = &main[main[..at].rfind("<w:p>").unwrap()..at];
    assert!(picture.contains("<w:drawing>"), "{picture}");
    assert!(
        picture.starts_with("<w:p><w:pPr><w:keepNext/><w:ind w:left=\"720\"/></w:pPr>"),
        "{picture}"
    );
    assert!(part(SOURCE, "word/styles.xml").contains("<w:name w:val=\"caption\"/>"));
}

#[test]
fn word_without_a_picture_has_no_caption_style() {
    let source = SOURCE.replace("![A small square](picture.png)", "Two.");
    assert!(!part(&source, "word/styles.xml").contains("Caption"));
}
