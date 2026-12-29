//! The contents list (SPEC 4), as the text outputs show it.

use tegas_core::{Options, Report};
use tegas_render::{render_html, render_latex, render_markdown};
use tegas_theme::{Theme, DEFAULT_THEME};

const BODY: &str = "## Scope\n\nText.\n\n### Rule [C-1]{ref}\n\nText.\n\n#### Deep\n\nText.\n\n### Run `make`\n\nText.\n\n#### Too deep\n\n##### Deeper\n\nText.\n\n## Scope\n\n| Id {id} |\n|---------|\n| C-1     |\n";

fn report(front: &str, body: &str) -> Report {
    let source = format!("---\nformat: 1\nprofile: blank@1.0\ntitle: A\n{front}---\n\n{body}");
    let profiles =
        |_: &str| Some(include_bytes!("../../../conformance/profiles/blank@1.0.json").to_vec());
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
fn html_lists_the_headings_in_nested_lists_with_links() {
    let report = report("lang: en\ncontents: 4\n", BODY);
    let html = render_html(&report, &theme(), &Default::default()).unwrap();
    let start = html.find("<nav").unwrap();
    let end = html.find("</nav>").unwrap();
    assert_eq!(
        &html[start..end],
        "<nav class=\"contents\" aria-labelledby=\"contents\">\n<h2 id=\"contents\">Contents</h2>\n\
         <ol>\n<li><a href=\"#h1\">Scope</a><ol>\n<li><a href=\"#h2\">Rule <span class=\"mono\">C-1</span></a><ol>\n\
         <li><a href=\"#h3\">Deep</a></li>\n</ol>\n</li>\n\
         <li><a href=\"#h4\">Run <code>make</code></a><ol>\n<li><a href=\"#h5\">Too deep</a></li>\n</ol>\n</li>\n</ol>\n</li>\n\
         <li><a href=\"#h6\">Scope</a></li>\n</ol>\n"
    );
    assert!(html.contains("<h4 id=\"h3\">"), "{html}");
    assert!(html.contains("</span>Deeper</h5>"), "{html}");
    assert!(!html.contains("<dt>Contents</dt>"), "{html}");
}

#[test]
fn markdown_and_latex_list_the_headings() {
    let report = report("lang: id\ncontents: 3\n", BODY);
    let markdown = render_markdown(&report, &theme()).unwrap();
    assert!(
        markdown.contains("**Daftar isi**\n\n- Scope\n  - Rule C-1\n  - Run `make`\n- Scope\n"),
        "{markdown}"
    );
    let latex = render_latex(&report, &theme(), &Default::default()).unwrap();
    assert!(latex
        .tex
        .contains("\\setcounter{tocdepth}{2}\n\\tableofcontents"));
    assert!(latex.tex.contains("\\section[{Scope}]{"), "{}", latex.tex);
    assert!(
        latex.tex.contains("\\subsubsection*{Too deep}"),
        "{}",
        latex.tex
    );
}

#[test]
fn nothing_is_shown_when_no_heading_fits() {
    let report = report("contents: 2\n", "Text only.\n");
    let html = render_html(&report, &theme(), &Default::default()).unwrap();
    assert!(!html.contains("contents"), "{html}");
}
