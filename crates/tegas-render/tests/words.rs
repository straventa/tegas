//! The words and the titles of a profile (SPEC 14.4), as the outputs show them.

use tegas_core::{Options, Report};
use tegas_render::{render_html, render_markdown};
use tegas_theme::{Theme, DEFAULT_THEME};

const PROFILE: &str = r#"{"profile-format": 2, "rule-set": 1, "name": "goods", "version": "1.0",
  "title": "Goods", "untagged-total": "error",
  "fields": {"state": "enum:state"}, "enums": {"state": ["good", "damaged"]},
  "labels": {"id": {"profile": "Jenis dokumen"}},
  "titles": {"id": "Barang"},
  "words": {"id": {"state": {"good": "Baik", "damaged": "Rusak"}},
            "en": {"state": {"good": "Fine", "damaged": "Broken"}}},
  "rules": []}"#;

const BODY: &str = "state: good\n---\n\n## Items\n\nIt is [damaged]{enum:state}, not [new]{enum:age}.\n\n| State {enum:state} | All {enum:state list} |\n|--------------------|-----------------------|\n| damaged            | good, damaged         |\n\n## age {enum}\n\n| Value |\n|-------|\n| new   |\n\n## Data {data}\n\n| Key   | Type       | Value |\n|-------|------------|-------|\n| state | enum:state | good  |\n";

fn report(lang: &str) -> Report {
    let lang = if lang.is_empty() {
        String::new()
    } else {
        format!("lang: {lang}\n")
    };
    let source = format!("---\nformat: 1\nprofile: goods@1.0\ntitle: A\n{lang}{BODY}");
    let profiles = |_: &str| Some(PROFILE.as_bytes().to_vec());
    let report = tegas_core::check(
        source.as_bytes(),
        &Options {
            profiles: &profiles,
            ..Options::default()
        },
    );
    assert!(!report.has_errors(), "{:?}", report.diagnostics);
    report
}

fn theme() -> Theme {
    Theme::parse(
        DEFAULT_THEME,
        tegas_theme::builtin_theme(DEFAULT_THEME).unwrap(),
    )
    .unwrap()
}

#[test]
fn a_value_of_a_list_of_the_profile_shows_its_word() {
    for (lang, good, damaged, line) in [
        ("id", "Baik", "Rusak", "Jenis dokumen:** Barang (goods@1.0)"),
        (
            "id-ID",
            "Baik",
            "Rusak",
            "Jenis dokumen:** Barang (goods@1.0)",
        ),
        ("en", "Fine", "Broken", "Profile:** Goods (goods@1.0)"),
        ("en-GB", "Fine", "Broken", "Profile:** Goods (goods@1.0)"),
        // Without `lang` the default locale of the theme decides: `id`.
        ("", "Baik", "Rusak", "Jenis dokumen:** Barang (goods@1.0)"),
    ] {
        let out = render_markdown(&report(lang), &theme()).unwrap();
        // The profile is not released, so the value stands beside its word.
        let (good, damaged) = (format!("{good} (good)"), format!("{damaged} (damaged)"));
        let plain = out.replace('\\', "");
        assert!(plain.contains(&format!("State:** {good}")), "{out}");
        assert!(
            plain.contains(&format!("It is {damaged}, not new.")),
            "{out}"
        );
        assert!(
            plain.contains(&format!("| {damaged} | {good}, {damaged} |")),
            "{out}"
        );
        // A data section keeps the value.
        assert!(plain.contains("| state | enum:state | good |"), "{out}");
        // The profile line is the last of the facts.
        let facts = plain.split("\n## ").next().unwrap().trim_end();
        assert!(facts.ends_with(line), "{out}");
    }
}

#[test]
fn a_released_profile_shows_the_word_alone() {
    let mut report = report("id");
    report.profile.as_mut().unwrap().released = true;
    let html = render_html(&report, &theme(), &Default::default()).unwrap();
    assert!(html.contains("<dd>Baik</dd>"), "{html}");
    assert!(html.contains("<td>Rusak</td>"), "{html}");
    assert!(
        html.contains("<dt>Jenis dokumen</dt><dd>Barang (goods@1.0)</dd>\n</dl>"),
        "{html}"
    );
}
