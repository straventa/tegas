//! Messages say what is wrong and show a right value. The words are not part
//! of the spec, so the conformance cases do not compare them.

use tegas_core::Options;

fn messages(body: &str) -> String {
    let input = format!("---\nformat: 1\nprofile: blank@1.0\ntitle: T\n---\n\n{body}");
    let profiles =
        |_: &str| Some(include_bytes!("../../../conformance/profiles/blank@1.0.json").to_vec());
    let options = Options {
        profiles: &profiles,
        ..Options::default()
    };
    tegas_core::check(input.as_bytes(), &options)
        .diagnostics
        .iter()
        .map(|d| format!("{} {}\n", d.code_name(), d.message))
        .collect()
}

#[test]
fn wrong_spellings_show_a_right_one() {
    for (value, right) in [
        ("[KWD 1.5]{money}", "KWD has 3 decimals: KWD 1.500"),
        ("[USD 6.00]{money}", "USD 1 when they are zero"),
        ("[JPY 1.5]{money}", "JPY has no decimals"),
        ("[90m]{duration}", "1h30m"),
        ("[1024 MiB]{size}", "1 GiB"),
        ("[31/12/2026]{date}", "2026-12-31"),
        ("[maybe]{enum:result}", "Use one of: pass, fail"),
    ] {
        let found = messages(&format!("{value}\n"));
        assert!(found.contains("T1502"), "{value}: {found}");
        assert!(found.contains(right), "{value}: {found}");
    }
}

#[test]
fn a_wrong_word_in_the_front_matter_shows_the_right_ones() {
    let input = b"---\nformat: 1\nprofile: record@1.0\ntitle: T\nstatus: maybe\n---\n";
    let report = tegas_core::check(input, &Options::default());
    let found = report.diagnostics.iter().find(|d| d.code == 1502).unwrap();
    assert!(found.message.contains("Use one of: proposed"), "{found:?}");
}

#[test]
fn sums_and_products_are_right_spellings() {
    let found = messages(
        "| Item | Amount {money sum} |\n|------|--------------------|\n| a    | USD 0.10           |\n| b    | USD 0.20           |\n| [T]{total} | USD 1 |\n",
    );
    assert!(
        found.contains("The rows add up to USD 0.30, but the cell says USD 1."),
        "{found}"
    );
    let input = b"---\nformat: 1\nprofile: deliverable@1.0\ntitle: T\n---\n\n## Cost\n\n| Item | Qty {count} | Unit price {money} | Amount {money sum} |\n|---|---|---|---|\n| a | 3 | USD 0.10 | USD 1 |\n";
    let report = tegas_core::check(input, &Options::default());
    assert!(
        report
            .diagnostics
            .iter()
            .any(|d| d.message.starts_with("The product is USD 0.30.")),
        "{:?}",
        report.diagnostics
    );
}

/// The messages for a `deliverable@1.0` document with this text.
fn deliverable(body: &str) -> String {
    let input = format!("---\nformat: 1\nprofile: deliverable@1.0\ntitle: T\n---\n\n{body}");
    tegas_core::check(input.as_bytes(), &Options::default())
        .diagnostics
        .iter()
        .map(|d| format!("{} {} {}\n", d.code_name(), d.severity.name(), d.message))
        .collect()
}

#[test]
fn a_wrong_shape_of_a_profile_or_theme_name_shows_the_right_one() {
    for (line, right) in [
        ("profile: uat", "version, such as uat@1.0"),
        ("profile: Deliverable@1.0", "version, such as uat@1.0"),
        (
            "profile: uat@1.0\ntheme: plain",
            "version, such as straventa@1.0",
        ),
    ] {
        let input = format!("---\nformat: 1\n{line}\ntitle: T\n---\n");
        let report = tegas_core::check(input.as_bytes(), &Options::default());
        let found = report.diagnostics.iter().find(|d| d.code == 1502).unwrap();
        assert!(found.message.contains(right), "{line}: {found:?}");
        assert!(!found.message.contains(". ."), "{line}: {found:?}");
    }
}

#[test]
fn a_missing_table_names_each_column() {
    let found = deliverable("## Signers\n\nNone.\n");
    for column in ["name", "organisation", "email"] {
        let wanted = format!("`signers` needs a table with the column `{column}`.");
        assert!(found.contains(&wanted), "{found}");
    }
}

#[test]
fn closed_marks_in_a_typed_cell_are_not_called_open() {
    for cell in ["**3**", "*3*", "3, **4**"] {
        let ty = if cell.contains(',') {
            "count list"
        } else {
            "count"
        };
        let found = messages(&format!("| A {{{ty}}} |\n|---|\n| {cell} |\n"));
        assert_eq!(
            found, "T1401 A typed cell takes plain text or code, without marks.\n",
            "{cell}"
        );
    }
    for body in ["| A {count} |\n|---|\n| **3 |\n", "**open\n"] {
        let found = messages(body);
        assert!(found.contains("Close the mark"), "{body}: {found}");
    }
}

#[test]
fn a_count_of_one_is_singular() {
    let found = deliverable("## Deliverables\n\n| ID | Name | Status |\n|---|---|---|\n");
    assert!(found.contains("`deliverables` needs 1 row."), "{found}");
}

#[test]
fn an_unknown_profile_says_how_to_list_the_known_ones() {
    let input = b"---\nformat: 1\nprofile: uat@9.9\ntitle: T\n---\n";
    let report = tegas_core::check(input, &Options::default());
    let found = &report.diagnostics[0];
    assert!(found.message.contains("`tegas profiles`"), "{found:?}");
}

#[test]
fn front_matter_faults_show_a_right_front_matter() {
    for input in [
        "hello\n",
        "---\nformat: 1\n",
        "---\nformat: 1\ntitle: T\n---\n",
    ] {
        let report = tegas_core::check(input.as_bytes(), &Options::default());
        let found = &report.diagnostics[0].message;
        assert!(found.contains("`profile: uat@1.0`"), "{input}: {found}");
    }
}

#[test]
fn a_right_spelling_is_shown_instead_of_the_general_advice() {
    let found = messages("[31/12/2026]{date}\n");
    assert!(found.ends_with("2026-12-31.\n"), "{found}");
}

#[test]
fn a_product_table_in_another_section_is_a_warning_that_names_the_section() {
    let table = "| Item | Qty {count} | Unit price {money} | Amount {money} |\n|---|---|---|---|\n| a | 9 | IDR 750000 | IDR 3000000 |\n";
    let wanted =
        "T2015 warning The products in this table are not checked. To check them, give the section the id `cost`.";
    for body in [format!("## Price\n\n{table}"), table.to_string()] {
        let found = deliverable(&body);
        assert!(found.contains(wanted), "{body}: {found}");
    }
    // A second section cannot have the id of the first one (T1701).
    let twice = deliverable(&format!("## Cost\n\n{table}\n## Extra\n\n{table}"));
    let wanted = "To check them, move the rows into the section `cost`.";
    assert!(twice.contains(wanted), "{twice}");
    for body in [
        format!("## Price {{#cost}}\n\n{table}"),
        format!("## Cost\n\n### Extra\n\n{table}"),
        // A renamed column, another type or no result is another table.
        format!("## Price\n\n{}", table.replace("Qty", "Number")),
        format!("## Price\n\n{}", table.replace("Amount {money}", "Amount")),
        format!(
            "## Price\n\n{}",
            table.replace("{money}", "{number}").replace("IDR ", "")
        ),
    ] {
        let found = deliverable(&body);
        assert!(!found.contains("T2015"), "{body}: {found}");
    }
}
