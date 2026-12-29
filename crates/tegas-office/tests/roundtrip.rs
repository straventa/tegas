//! A Word file with a contents list, a note, captions, places for a pen and a
//! profile of its own gives its source back, and not after a change.

use tegas_office::*;

const PROFILE: &str = r#"{"profile-format": 2, "rule-set": 1, "name": "goods", "version": "1.0",
  "title": "Goods", "untagged-total": "error",
  "fields": {"state": "enum:state"}, "enums": {"state": ["good", "damaged"]},
  "titles": {"en": "Goods note"},
  "words": {"en": {"state": {"good": "Fine", "damaged": "Broken"}}},
  "rules": []}"#;

const SOURCE: &str = "---\nformat: 1\nprofile: goods@1.0\ntitle: A\nlang: en\nstate: good\ncontents: 3\n---\n\n## Scope\n\nText.\n\n> **Note.** One.\n>\n> Two.\n>\n> - Three\n>\n> ![A dot](dot.png)\n\n### Parts\n\n![A square](dot.png)\n\n| State {enum:state} | Signature {handwritten} |\n|--------------------|-------------------------|\n| damaged            |                         |\n";

const PICTURE: &[u8] = include_bytes!("data/picture.png");

fn profiles(_: &str) -> Option<Vec<u8>> {
    Some(PROFILE.as_bytes().to_vec())
}

fn word() -> Vec<u8> {
    let files = [("dot.png".to_string(), PICTURE.to_vec())];
    let options = ExportOptions {
        profiles: &profiles,
        files: &files,
        embed_source: true,
        ..ExportOptions::default()
    };
    export_docx(SOURCE.as_bytes(), &options).unwrap()
}

fn import(file: &[u8]) -> Import {
    let options = ImportOptions {
        profiles: &profiles,
        profile: "goods@1.0",
        ..ImportOptions::default()
    };
    import_docx(file, &options).unwrap()
}

/// The file with `from` of one part written as `to`, each time it is there.
fn changed(file: &[u8], part: &str, from: &str, to: &str) -> Vec<u8> {
    let mut parts: Vec<(String, Vec<u8>)> = zip::open(file).unwrap().parts.into_iter().collect();
    let found = parts.iter_mut().find(|p| p.0 == part).unwrap();
    let text = String::from_utf8(found.1.clone()).unwrap();
    assert!(text.contains(from), "{from} is not in {text}");
    found.1 = text.replace(from, to).into_bytes();
    zip::write(&parts).unwrap()
}

fn assert_same_source(file: &[u8]) {
    match import(file).source {
        EmbeddedSource::Match { source, .. } => assert_eq!(source, SOURCE.as_bytes()),
        other => panic!("{other:?}"),
    }
}

const DOCUMENT: &str = "word/document.xml";
const PAGE: &str =
    "<w:fldChar w:fldCharType=\"separate\"/></w:r><w:r><w:fldChar w:fldCharType=\"end\"/></w:r>";

fn page_numbers(shown: &str) -> Vec<u8> {
    let filled = PAGE.replace(
        "</w:r><w:r>",
        &format!("</w:r><w:r><w:t>{shown}</w:t></w:r><w:r>"),
    );
    changed(&word(), DOCUMENT, PAGE, &filled)
}

#[test]
fn the_source_comes_back_also_after_the_page_numbers_are_filled_in() {
    assert_same_source(&word());
    assert_same_source(&page_numbers("12"));
}

#[test]
fn the_draft_has_the_contents_the_note_and_one_line_for_each_picture_text() {
    let draft = import(&page_numbers("2")).tegas;
    for wanted in [
        "\ncontents: 3\n",
        "> **Note.** One.\n>\n> Two.\n>\n> - Three\n>\n> ![A dot](image-1.png)\n\n",
        "![A square](image-2.png)\n",
    ] {
        assert!(draft.contains(wanted), "{wanted}\n{draft}");
    }
    assert_eq!(draft.matches("A dot").count(), 1, "{draft}");
    assert_eq!(draft.matches("A square").count(), 1, "{draft}");
    assert_eq!(draft.matches("Scope").count(), 1, "{draft}");
    assert!(!draft.contains("Contents"), "{draft}");
}

#[test]
fn one_added_sentence_anywhere_is_a_difference() {
    let added = "<w:p><w:r><w:t>Added sentence.</w:t></w:r></w:p>";
    let in_note = format!("{added}</w:tc></w:tr></w:tbl>");
    let in_contents = format!("{added}</w:sdtContent>");
    let cases = [
        // In the contents list, as a line and at the end of one.
        ("</w:sdtContent>", in_contents.as_str()),
        ("<w:r><w:tab/></w:r>", "<w:r><w:t> Added sentence.</w:t><w:tab/></w:r>"),
        // In the note, as a paragraph.
        ("<w:t xml:space=\"preserve\">Two.</w:t></w:r></w:p>", "<w:t xml:space=\"preserve\">Two.</w:t></w:r></w:p><w:p><w:r><w:t>Added sentence.</w:t></w:r></w:p>"),
        // In the text of a picture.
        (">A square</w:t>", ">A square. Added sentence.</w:t>"),
        // In a place for a pen.
        ("<w:pStyle w:val=\"TableText\"/></w:pPr></w:p></w:tc>", "<w:pStyle w:val=\"TableText\"/></w:pPr><w:r><w:t>Added sentence.</w:t></w:r></w:p></w:tc>"),
        // Beside what the profile says.
        ("Goods note (goods@1.0)", "Goods note (goods@1.0) Added sentence."),
    ];
    let mut files: Vec<Vec<u8>> = cases
        .iter()
        .map(|(from, to)| changed(&word(), DOCUMENT, from, to))
        .collect();
    files.push(changed(
        &word(),
        DOCUMENT,
        "</w:tc></w:tr></w:tbl><w:p>",
        &format!("{in_note}<w:p>"),
    ));
    files.push(page_numbers("2 Added sentence."));
    for (i, file) in files.iter().enumerate() {
        let import = import(file);
        match import.source {
            EmbeddedSource::Differs { differences } => assert!(
                differences.join("\n").contains("Added sentence"),
                "{i}: {differences:?}"
            ),
            other => panic!("{i}: {other:?}"),
        }
        assert!(
            import.tegas.contains("Added sentence"),
            "{i}: {}",
            import.tegas
        );
    }
}

#[test]
fn a_heading_in_a_note_follows_the_note_and_is_a_difference() {
    let heading =
        "<w:p><w:pPr><w:pStyle w:val=\"Heading1\"/></w:pPr><w:r><w:t>Moved</w:t></w:r></w:p>";
    let file = changed(
        &word(),
        DOCUMENT,
        "<w:tblCaption w:val=\"tegas-note\"/>",
        "<w:tblCaption w:val=\"tegas-note\"/>",
    );
    let file = changed(
        &file,
        DOCUMENT,
        "<w:t xml:space=\"preserve\">Two.</w:t></w:r></w:p>",
        &format!("<w:t xml:space=\"preserve\">Two.</w:t></w:r></w:p>{heading}"),
    );
    let import = import(&file);
    assert!(matches!(import.source, EmbeddedSource::Differs { .. }));
    let moved = "> Two.\n\n## Moved\n\n> - Three\n";
    assert!(import.tegas.contains(moved), "{}", import.tegas);
    let dropped = import.report.dropped.join("\n");
    assert!(dropped.contains("a heading inside a note"), "{dropped}");
}

#[test]
fn paragraphs_in_a_quote_style_become_one_note() {
    let style = "<w:style w:type=\"paragraph\" w:styleId=\"Q\"><w:name w:val=\"Intense Quote\"/></w:style></w:styles>";
    let quoted = |text: &str| {
        format!("<w:p><w:pPr><w:pStyle w:val=\"Q\"/></w:pPr><w:r><w:t>{text}</w:t></w:r></w:p>")
    };
    let file = changed(&word(), "word/styles.xml", "</w:styles>", style);
    let two = format!("{}{}<w:sectPr>", quoted("Said."), quoted("Then."));
    let file = changed(&file, DOCUMENT, "<w:sectPr>", &two);
    let draft = import(&file).tegas;
    assert!(draft.ends_with("> Said.\n>\n> Then.\n"), "{draft}");
}

/// LibreOffice drops the caption of a table and keeps a bookmark.
#[test]
fn a_note_is_known_without_the_caption_of_its_table() {
    let file = changed(
        &word(),
        DOCUMENT,
        "<w:tblCaption w:val=\"tegas-note\"/>",
        "",
    );
    assert_same_source(&file);
    assert!(import(&file).tegas.contains("> **Note.** One.\n>\n> Two."));
}

#[test]
fn a_table_of_one_cell_is_not_a_note() {
    let table = "<w:tbl><w:tblGrid><w:gridCol w:w=\"1000\"/></w:tblGrid><w:tr><w:tc><w:p><w:r>\
        <w:t>Alone</w:t></w:r></w:p></w:tc></w:tr></w:tbl><w:p/><w:sectPr>";
    let draft = import(&changed(&word(), DOCUMENT, "<w:sectPr>", table)).tegas;
    assert!(draft.contains("| Alone |"), "{draft}");
}

#[test]
fn a_code_block_keeps_its_language() {
    let source = "---\nformat: 1\nprofile: blank@1.0\ntitle: A\nlang: en\n---\n\n## Data\n\n\
        ```csv\na,b\n1,2\n```\n\n```c++\nint x;\n```\n\n```\nplain\n```\n\n\
        ```\nother\n```\n";
    let blank =
        |_: &str| Some(include_bytes!("../../../conformance/profiles/blank@1.0.json").to_vec());
    let options = ExportOptions {
        profiles: &blank,
        ..ExportOptions::default()
    };
    let file = export_docx(source.as_bytes(), &options).unwrap();
    let draft = import_docx(&file, &ImportOptions::default()).unwrap().tegas;
    for block in [
        "```csv\na,b\n1,2\n```",
        "```c++\nint x;\n```",
        "```\nplain\n```",
        "```\nother\n```",
    ] {
        assert!(draft.contains(block), "{block}\n{draft}");
    }

    // A quote that somebody adds in Word directly above each line of code.
    let style = "<w:style w:type=\"paragraph\" w:styleId=\"Q\"><w:name w:val=\"Quote\"/></w:style></w:styles>";
    let file = changed(&file, "word/styles.xml", "</w:styles>", style);
    let code = "<w:p><w:pPr><w:pStyle w:val=\"TegasCode\"/>";
    let quote = "<w:p><w:pPr><w:pStyle w:val=\"Q\"/></w:pPr><w:r><w:t>Said.</w:t></w:r></w:p>";
    let file = changed(&file, DOCUMENT, code, &format!("{quote}{code}"));
    let draft = import_docx(&file, &ImportOptions::default()).unwrap().tegas;
    assert!(draft.contains("> Said.\n\n```csv\na,b\n```"), "{draft}");
}
