//! Notes (SPEC 5.8), as the text outputs show them.

use tegas_core::{Options, Report};
use tegas_render::{render_html, render_latex, render_markdown, Attachments};
use tegas_theme::{Theme, DEFAULT_THEME};

const BODY: &str =
    "## Part {#part}\n\n> **Note.** See [here](#part).\n>\n> - [C-1]{id}\n>\n> ![A screen](a.png)\n\n[C-1]{ref}\n";

fn report() -> Report {
    let source = format!("---\nformat: 1\nprofile: blank@1.0\ntitle: A\n---\n\n{BODY}");
    let profiles =
        |_: &str| Some(include_bytes!("../../../conformance/profiles/blank@1.0.json").to_vec());
    let files = ["a.png".to_string()];
    let report = tegas_core::check(
        source.as_bytes(),
        &Options {
            profiles: &profiles,
            attachments: &files,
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

fn files() -> Attachments {
    let png = [
        &b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR"[..],
        &[0, 0, 0, 1, 0, 0, 0, 1, 8, 0, 0, 0, 0, 0, 0, 0, 0],
    ]
    .concat();
    Attachments::from([("a.png".to_string(), png)])
}

#[test]
fn a_note_counts_as_used_files_and_shows_in_each_text_output() {
    let report = report();
    let document = report.document.as_ref().unwrap();
    assert_eq!(document.referenced_files(), ["a.png"]);

    let html = render_html(&report, &theme(), &files()).unwrap();
    let start = html.find("<div class=\"note\" role=\"note\">").unwrap();
    let note = &html[start..start + html[start..].find("</div>").unwrap()];
    for part in ["<strong>Note.</strong>", "<li>", "<img alt=\"A screen\""] {
        assert!(note.contains(part), "{part} in {note}");
    }
    assert!(html.contains(".note{margin"), "the style of a note");

    let markdown = render_markdown(&report, &theme()).unwrap();
    assert!(markdown.contains("\n> **Note.** See here.\n"), "{markdown}");
    assert!(
        markdown.contains("\n>\n> ![A screen](a.png)\n"),
        "{markdown}"
    );

    let latex = render_latex(&report, &theme(), &files()).unwrap().tex;
    let note = &latex[latex.find("\\begin{quote}").unwrap()..latex.find("\\end{quote}").unwrap()];
    assert!(note.contains("\\includegraphics"), "{note}");
}
