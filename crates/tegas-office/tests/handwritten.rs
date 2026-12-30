//! Places to fill with a pen, in Word and Excel.

use tegas_core::ast::BlockKind;
use tegas_office::*;

const SOURCE: &str = "---\nformat: 1\nprofile: blank@1.0\ntitle: A\n---\n\n| Party {text} | Initials {handwritten} | Date {handwritten} |\n|--------------|------------------------|--------------------|\n| Client       |                        |                    |\n| Vendor       |                        |                    |\n";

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

const SIGNERS: &str = "---\nformat: 1\nprofile: blank@1.0\ntitle: A\n---\n\n| Name {text optional} | Organisation {text} | Signature {handwritten} | Date {handwritten} |\n|----------------------|---------------------|-------------------------|--------------------|\n| Rina Sample          | Client Example      |                         |                    |\n|                      | Vendor Example      |                         |                    |\n| Omar Example         | Witness Example     |                         |                    |\n";

/// The text of the cells of the first table of a source, with its header.
fn cells(source: &[u8]) -> Vec<Vec<String>> {
    let document = tegas_core::parse(source).document.unwrap();
    let table = document.blocks.iter().find_map(|b| match &b.kind {
        BlockKind::Table(table) => Some(table),
        _ => None,
    });
    let table = table.unwrap();
    let names = table.columns.iter().map(|c| c.name.clone()).collect();
    let rows = table.rows.iter();
    let rows = rows.map(|r| r.cells.iter().map(|c| c.plain_text()).collect());
    std::iter::once(names).chain(rows).collect()
}

#[test]
fn word_shows_signers_beside_each_other_and_reads_them_as_a_table() {
    let blank =
        |_: &str| Some(include_bytes!("../../../conformance/profiles/blank@1.0.json").to_vec());
    for theme in ["straventa@1.0", "form@1.0", "paper@1.0", "guide@1.0"] {
        let source = SIGNERS.replace("title: A", &format!("title: A\ntheme: {theme}"));
        for embed_source in [true, false] {
            let options = ExportOptions {
                profiles: &blank,
                embed_source,
                ..ExportOptions::default()
            };
            let word = export_docx(source.as_bytes(), &options).unwrap();
            let parts = zip::open(&word).unwrap().parts;
            let main = String::from_utf8(parts["word/document.xml"].clone()).unwrap();
            // Two rows of blocks, the lower one with one signer.
            let height = "<w:trHeight w:val=\"1417\" w:hRule=\"atLeast\"/>";
            assert_eq!(main.matches(height).count(), 2, "{theme}: {main}");
            assert_eq!(main.matches(">Signature: <").count(), 3, "{theme}: {main}");

            let import = import_docx(&word, &ImportOptions::default()).unwrap();
            if embed_source {
                assert!(
                    matches!(import.source, EmbeddedSource::Match { .. }),
                    "{theme}: {:?}",
                    import.source
                );
                continue;
            }
            let found = cells(import.tegas.as_bytes());
            let want = [
                ["Organisation", "Name", "Signature", "Date"],
                ["Client Example", "Rina Sample", "", ""],
                ["Vendor Example", "", "", ""],
                ["Witness Example", "Omar Example", "", ""],
            ];
            assert_eq!(found, want, "{theme}: {}", import.tegas);
        }
    }
}

/// The cells after a Word export of a table, a change of the Word text, and an
/// import, and whether the embedded source matches.
fn there_and_back(table: &str, change: impl Fn(String) -> String) -> (Vec<Vec<String>>, bool) {
    let blank =
        |_: &str| Some(include_bytes!("../../../conformance/profiles/blank@1.0.json").to_vec());
    let source = format!("---\nformat: 1\nprofile: blank@1.0\ntitle: A\n---\n\n{table}");
    let options = ExportOptions {
        profiles: &blank,
        embed_source: true,
        ..ExportOptions::default()
    };
    let word = export_docx(source.as_bytes(), &options).unwrap();
    let mut parts = zip::open(&word).unwrap().parts;
    let main = String::from_utf8(parts["word/document.xml"].clone()).unwrap();
    parts.insert("word/document.xml".into(), change(main).into_bytes());
    let parts: Vec<_> = parts.into_iter().collect();
    let import = import_docx(&zip::write(&parts).unwrap(), &ImportOptions::default()).unwrap();
    let same = matches!(import.source, EmbeddedSource::Match { .. });
    (cells(import.tegas.as_bytes()), same)
}

#[test]
fn a_blank_name_or_role_stays_in_its_column() {
    for (table, want) in [
        (
            "| Role {text optional} | Organisation {text optional} | Signature {handwritten} |\n|---|---|---|\n| | Client | |\n| Lead | | |\n| | | |\n",
            vec![["Role", "Organisation", "Signature"], ["", "Client", ""], ["Lead", "", ""], ["", "", ""]],
        ),
        (
            "| Initials {handwritten} | Stamp {handwritten} | Signature {handwritten} |\n|---|---|---|\n| | | |\n| | | |\n",
            vec![["Initials", "Stamp", "Signature"], ["", "", ""], ["", "", ""]],
        ),
        (
            "| Name {text} | Phone \\| mail {text} | Signature {handwritten} |\n|---|---|---|\n| Rina | 000 | |\n",
            vec![["Name", "Phone | mail", "Signature"], ["Rina", "000", ""]],
        ),
    ] {
        let (found, same) = there_and_back(table, |main| main);
        assert_eq!(found, want, "{table}");
        assert!(same, "{table}");
    }
}

#[test]
fn a_change_of_signature_blocks_in_word_is_never_hidden() {
    let table = "| Name {text} | Signature {handwritten} |\n|---|---|\n| Rina | |\n| Omar | |\n";
    let typed = |from: &'static str, to: &'static str| {
        move |main: String| {
            assert!(main.contains(from), "{main}");
            main.replacen(from, to, 1)
        }
    };
    // In the space between the blocks, in a box, and in place of a label.
    let gap = "<w:p><w:pPr><w:pStyle w:val=\"TableText\"/><w:keepNext/></w:pPr></w:p>";
    let changes = [
        typed(gap, "<w:p><w:r><w:t>Void</w:t></w:r></w:p>"),
        typed("Signature: ", "Signature: Void"),
        typed("Signature: ", "Void: "),
    ];
    for (n, change) in changes.iter().enumerate() {
        let (found, same) = there_and_back(table, change);
        assert!(!same, "change {n}");
        let all = found.concat().join(" ");
        assert!(
            all.contains("Void") && all.contains("Rina") && all.contains("Omar"),
            "{all}"
        );
    }
}
