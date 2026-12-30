//! Checks on the laid out pages, before they become PDF bytes.

use super::*;
use crate::cases;
use typst::layout::Abs;
use typst::visualize::{Geometry, Paint};

fn theme() -> Theme {
    Theme::parse(
        tegas_theme::DEFAULT_THEME,
        tegas_theme::builtin_theme(tegas_theme::DEFAULT_THEME).unwrap(),
    )
    .unwrap()
}

/// Typst's own accessibility checks: title, heading order, alt texts and
/// table headers.
#[test]
fn samples_pass_the_accessibility_checks() {
    let theme = theme();
    for (name, report, attachments) in cases::samples() {
        let (data, maths, _) = document_data(&report, &theme, &attachments).unwrap();
        for standard in [PdfStandard::Ua_1, PdfStandard::A_3a] {
            compile(&theme, data.clone(), &cases::stamp(), standard, maths)
                .unwrap_or_else(|e| panic!("{name}: {e}"));
        }
    }
}

/// One run of text on one page.
struct Run {
    x: Abs,
    y: Abs,
    item: TextItem,
}

/// The text of each page as laid out, with the page width and height.
fn pages(source: &str, files: &[&str]) -> Vec<(Abs, Abs, Vec<Run>)> {
    let files = cases::attachments(files);
    let report = cases::report(source, &files);
    assert!(!report.has_errors(), "{:?}", report.diagnostics);
    let theme = theme();
    let (data, maths, _) = document_data(&report, &theme, &files).unwrap();
    let document = typst::compile::<PagedDocument>(&world(&theme, data, maths))
        .output
        .unwrap_or_else(|e| panic!("{}", messages(&e)));
    document
        .pages()
        .iter()
        .map(|page| {
            let mut all = Vec::new();
            super::runs(&page.frame, Point::zero(), &mut all);
            let all = all.into_iter().map(|(at, item)| Run {
                x: at.x,
                y: at.y,
                item: item.clone(),
            });
            (page.frame.width(), page.frame.height(), all.collect())
        })
        .collect()
}

fn document(body: &str) -> String {
    format!("---\nformat: 1\nprofile: blank@1.0\ntitle: A\n---\n\n{body}")
}

fn money_table(columns: usize, amount: &str) -> String {
    let head: String = (0..columns).map(|i| format!(" C{i} {{money}} |")).collect();
    let row: String = (0..columns).map(|_| format!(" {amount} |")).collect();
    document(&format!(
        "| Item |{head}\n|---|{}\n| Thing |{row}\n",
        "---|".repeat(columns)
    ))
}

fn in_formula(run: &Run) -> bool {
    run.item.font.info().family == tegas_theme::MATHS.name
}

/// No run is outside its page, and no two runs are printed over each other.
fn assert_readable(name: &str, source: &str, files: &[&str]) {
    for (number, (width, height, runs)) in pages(source, files).iter().enumerate() {
        let boxes: Vec<_> = runs
            .iter()
            .map(|r| {
                let size = r.item.size.to_pt();
                let (x, y) = (r.x.to_pt(), r.y.to_pt());
                (x, x + r.item.width().to_pt(), y - 0.6 * size, y, r)
            })
            .collect();
        for (i, a) in boxes.iter().enumerate() {
            let text = a.4.item.text.as_str();
            assert!(
                a.0 > -0.5 && a.1 < width.to_pt() + 0.5 && a.2 > -0.5 && a.3 < height.to_pt(),
                "{name}: page {number}: `{text}` leaves the page"
            );
            for b in &boxes[i + 1..] {
                // Inside a formula, scripts, accents and roots are set into
                // each other. Text over a formula still fails.
                if in_formula(a.4) && in_formula(b.4) {
                    continue;
                }
                let across = a.1.min(b.1) - a.0.max(b.0);
                let down = a.3.min(b.3) - a.2.max(b.2);
                assert!(
                    across < 0.6 || down < 0.6,
                    "{name}: page {number}: `{text}` is over `{}`",
                    b.4.item.text
                );
            }
        }
    }
}

#[test]
fn samples_stay_on_the_page_without_overlap() {
    for (name, text, files) in cases::SAMPLES {
        assert_readable(name, text, files);
    }
}

/// Every glyph is the one the font has for its character, so that no font
/// feature can show another character.
#[test]
fn no_character_is_shown_as_another() {
    let source = document(
        "| Code | Note |\n|---|---|\n| web2x4 | A 10x200x3 board at 0x7fff |\n\n\
         Mail ops2x1@client.example about 3x3, 1/2, -> and != now.\n\n## Size 2x4\n",
    );
    let mut wrong = Vec::new();
    for (_, _, runs) in pages(&source, &[]) {
        for run in runs {
            for glyph in &run.item.glyphs {
                let range = usize::from(glyph.range.start)..usize::from(glyph.range.end);
                let mut chars = run.item.text[range].chars();
                let (Some(c), None) = (chars.next(), chars.next()) else {
                    continue;
                };
                let plain = run.item.font.ttf().glyph_index(c);
                if plain.map(|g| g.0) != Some(glyph.id) {
                    wrong.push((run.item.text.to_string(), c));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

#[test]
fn wide_money_tables_are_readable() {
    for (columns, amount) in [
        (9, "IDR 1250000000"),
        (10, "IDR 1250000000"),
        (9, "IDR 123456789012345"),
    ] {
        assert_readable(
            &format!("{columns} x {amount}"),
            &money_table(columns, amount),
            &[],
        );
    }
}

#[test]
fn a_table_that_cannot_fit_is_an_error() {
    let theme = theme();
    for columns in [30, 60] {
        let line =
            |word: &str| -> String { (0..columns).map(|i| format!(" {word}{i} |")).collect() };
        let source = document(&format!(
            "|{}\n|{}\n|{}\n",
            line("Column"),
            "---|".repeat(columns),
            line("value")
        ));
        let files = Attachments::new();
        let report = cases::report(&source, &files);
        assert!(!report.has_errors(), "{:?}", report.diagnostics);
        let made = render_pdf(&report, &theme, &files, &cases::stamp());
        assert!(
            matches!(made, Err(RenderError::DoesNotFit(_))),
            "{columns}: {:?}",
            made.map(|b| b.len())
        );
    }
}

#[test]
fn long_titles_stay_on_the_page() {
    let words: String = (0..120).map(|i| format!("titleword{i:02} ")).collect();
    for title in [
        format!("{}ENDTITLE", "T".repeat(200)),
        format!("{words}ENDTITLE"),
    ] {
        let source = format!("---\nformat: 1\nprofile: blank@1.0\ntitle: {title}\n---\n\nBody.\n");
        assert_readable("title", &source, &[]);
    }
}

#[test]
fn long_words_and_values_stay_on_the_page() {
    let long = "W".repeat(70);
    let source = document(&format!(
        "## {long}\n\n{long}\n\n```\n{long}\n```\n\n![{long}](a.png)\n\n| A | B |\n|---|---|\n| {long} | {long} |\n"
    ));
    assert_readable("long words", &source, &["a.png"]);
}

/// Where the lines of the boxes for a pen are: each x of an upright line and
/// each y of a level line, on each page.
fn box_lines(frame: &Frame, at: Point, color: &str, xs: &mut Vec<f64>, ys: &mut Vec<f64>) {
    for (place, item) in frame.items() {
        let place = at + *place;
        match item {
            FrameItem::Group(group) => box_lines(&group.frame, place, color, xs, ys),
            FrameItem::Shape(shape, _) => {
                let (Geometry::Line(to), Some(stroke)) = (&shape.geometry, &shape.stroke) else {
                    continue;
                };
                let Paint::Solid(paint) = &stroke.paint else {
                    continue;
                };
                if paint.to_hex() != color || stroke.thickness != Abs::pt(0.5) {
                    continue;
                }
                if to.x == Abs::zero() {
                    xs.push(place.x.to_pt());
                } else {
                    ys.push(place.y.to_pt());
                }
            }
            _ => {}
        }
    }
}

/// The distances between the lines that are at different places.
fn gaps(mut all: Vec<f64>) -> Vec<f64> {
    all.sort_by(f64::total_cmp);
    all.dedup_by(|a, b| (*a - *b).abs() < 0.1);
    all.windows(2).map(|w| w[1] - w[0]).collect()
}

#[test]
fn a_place_for_a_pen_is_at_least_40_by_25_mm() {
    use tegas_theme::{PageSize, Tables};
    let layouts = [Tables::Rows, Tables::Grid, Tables::Open, Tables::Stripes];
    let millimetres = |n: f64| n * 72.0 / 25.4;
    for parties in 2..=4 {
        let rows = "| Client Example | Rina | | |\n".repeat(parties);
        let source = document(&format!(
            "| Party {{text}} | Name {{text}} | Initials {{handwritten}} | Date {{handwritten}} |\n|---|---|---|---|\n{rows}"
        ));
        let report = cases::report(&source, &Default::default());
        assert!(!report.has_errors(), "{:?}", report.diagnostics);
        for tables in layouts {
            for size in [PageSize::A4, PageSize::A5] {
                let mut theme = theme();
                theme.layout.tables = tables;
                theme.page_size = size;
                let muted = Palette::of(&theme).muted.to_lowercase();
                let (data, maths, _) = document_data(&report, &theme, &Default::default()).unwrap();
                let document = typst::compile::<PagedDocument>(&world(&theme, data, maths))
                    .output
                    .unwrap_or_else(|e| panic!("{}", messages(&e)));
                let mut boxes = 0;
                for page in document.pages() {
                    let (mut xs, mut ys) = (Vec::new(), Vec::new());
                    box_lines(&page.frame, Point::zero(), &muted, &mut xs, &mut ys);
                    let (wide, tall) = (gaps(xs), gaps(ys));
                    let id = format!("{parties} parties, {tables:?}, {size:?}: {wide:?} {tall:?}");
                    if wide.is_empty() {
                        continue;
                    }
                    assert_eq!(wide.len(), 2, "{id}");
                    assert!(wide.iter().all(|w| *w > millimetres(40.0) - 0.5), "{id}");
                    assert!(tall.iter().all(|h| *h > millimetres(25.0) - 0.5), "{id}");
                    boxes += tall.len();
                }
                assert_eq!(boxes, parties, "{tables:?}, {size:?}");
            }
        }
    }
}

#[test]
fn signers_have_blocks_beside_each_other_in_every_layout() {
    use tegas_theme::{PageSize, Tables};
    let source = document(
        "| Name {text optional} | Organisation {text} | Signature {handwritten} | Date {handwritten} |\n|---|---|---|---|\n| Rina Sample | Client Example | | |\n| | Vendor Example | | |\n| Omar Example | Witness Example | | |\n",
    );
    let report = cases::report(&source, &Default::default());
    assert!(!report.has_errors(), "{:?}", report.diagnostics);
    let millimetres = |n: f64| n * 72.0 / 25.4;
    for tables in [Tables::Rows, Tables::Grid, Tables::Open, Tables::Stripes] {
        for size in [PageSize::A4, PageSize::A5] {
            let id = format!("{tables:?}, {size:?}");
            let mut theme = theme();
            theme.layout.tables = tables;
            theme.page_size = size;
            let (data, maths, _) = document_data(&report, &theme, &Default::default()).unwrap();
            let document = typst::compile::<PagedDocument>(&world(&theme, data, maths))
                .output
                .unwrap_or_else(|e| panic!("{id}: {}", messages(&e)));
            let mut found = Vec::new();
            for page in document.pages() {
                let mut all = Vec::new();
                runs(&page.frame, Point::zero(), &mut all);
                found.extend(all.iter().map(|r| {
                    let place = (r.0.x.to_pt(), r.0.y.to_pt());
                    (r.1.text.to_string(), place)
                }));
            }
            let places = |word: &str| -> Vec<(f64, f64)> {
                let same = found.iter().filter(|f| f.0.contains(word));
                same.map(|f| f.1).collect()
            };
            let (names, dates) = (places("Signature:"), places("Date:"));
            assert_eq!((names.len(), dates.len()), (3, 3), "{id}: {found:?}");
            // Two signers beside each other, and the third one below the first.
            assert_eq!(names[0].1, names[1].1, "{id}");
            assert!(names[1].0 - names[0].0 > millimetres(50.0), "{id}");
            assert_eq!(names[0].0, names[2].0, "{id}");
            for (name, date) in names.iter().zip(&dates) {
                assert!(date.1 - name.1 >= millimetres(25.0), "{id}");
            }
        }
    }

    let html = crate::render_html(&report, &theme(), &Default::default()).unwrap();
    let boxed = "<td class=\"pen\"><span>Signature:</span> </td>";
    assert_eq!(html.matches(boxed).count(), 3, "{html}");
    let blank = "<td class=\"blank\"><span>Date:</span> </td>";
    assert_eq!(html.matches(blank).count(), 3, "{html}");
    assert_eq!(html.matches("<table class=\"signers").count(), 2);
    let latex = crate::render_latex(&report, &theme(), &Default::default()).unwrap();
    assert_eq!(latex.tex.matches("Signature: ").count(), 3, "{}", latex.tex);
}

#[test]
fn signers_that_do_not_fit_beside_each_other_keep_their_text() {
    let long = "All parts were seen. ".repeat(300);
    let word = "W".repeat(40);
    for (id, name, note) in [
        ("one below the other", word.as_str(), "Seen"),
        ("a table", "Rina", long.as_str()),
    ] {
        let source = document(&format!(
            "| Name {{text}} | Note {{text}} | Signature {{handwritten}} |\n|---|---|---|\n| {name} | {note} | |\n| Omar | Seen | |\n"
        ));
        let report = cases::report(&source, &Default::default());
        assert!(!report.has_errors(), "{id}: {:?}", report.diagnostics);
        assert_readable(id, &source, &[]);
        let latex = crate::render_latex(&report, &theme(), &Default::default()).unwrap();
        assert_eq!(
            latex.tex.contains("longtable}{"),
            id == "a table",
            "{id}: {}",
            latex.tex
        );
    }
}

#[test]
fn a_total_row_has_no_box_for_a_pen() {
    let source = document(
        "| Item | Cost {money sum} | Initials {handwritten} |\n|---|---|---|\n| A | IDR 1 | |\n| [Total]{total} | IDR 1 | |\n",
    );
    let report = cases::report(&source, &Default::default());
    assert!(!report.has_errors(), "{:?}", report.diagnostics);
    let html = crate::render_html(&report, &theme(), &Default::default()).unwrap();
    assert_eq!(html.matches("<td class=\"pen\"></td>").count(), 1, "{html}");
    assert!(html.contains("td.pen{height:25mm"));
}

/// The text of each line of a page, from the top.
fn lines(runs: &[Run]) -> Vec<String> {
    let mut all: Vec<&Run> = runs.iter().collect();
    all.sort_by(|a, b| {
        (a.y.to_pt(), a.x.to_pt())
            .partial_cmp(&(b.y.to_pt(), b.x.to_pt()))
            .unwrap()
    });
    let mut out: Vec<(Abs, String)> = Vec::new();
    for run in all {
        match out.last_mut() {
            Some((y, text)) if (run.y - *y).abs() < Abs::pt(2.0) => {
                text.push_str(&run.item.text);
            }
            _ => out.push((run.y, run.item.text.to_string())),
        }
    }
    out.into_iter().map(|line| line.1).collect()
}

#[test]
fn the_contents_list_gives_the_page_of_each_heading() {
    let long = "A line of text.\n\n".repeat(60);
    let wide = money_table(12, "IDR 1500000000");
    let wide = &wide[wide.find("| Item").unwrap()..];
    let source = document(&format!(
        "## First part\n\n{long}## Same name\n\n{long}### Run `make` [C-1]{{id}}\n\n{wide}\n## Same name\n\nText.\n"
    ))
    .replace("title: A\n", "title: A\nlang: en\ncontents: 3\n");
    let cover = tegas_theme::Title::Cover;
    for title in [None, Some(cover)] {
        let report = cases::report(&source, &Default::default());
        assert!(!report.has_errors(), "{:?}", report.diagnostics);
        let mut theme = theme();
        if let Some(title) = title {
            theme.layout.title = title;
        }
        let (data, maths, _) = document_data(&report, &theme, &Default::default()).unwrap();
        let document = typst::compile::<PagedDocument>(&world(&theme, data, maths))
            .output
            .unwrap_or_else(|e| panic!("{}", messages(&e)));
        let pages: Vec<Vec<String>> = document
            .pages()
            .iter()
            .map(|page| {
                let mut all = Vec::new();
                super::runs(&page.frame, Point::zero(), &mut all);
                let all: Vec<Run> = all
                    .into_iter()
                    .map(|(at, item)| Run {
                        x: at.x,
                        y: at.y,
                        item: item.clone(),
                    })
                    .collect();
                lines(&all)
            })
            .collect();
        let list = pages
            .iter()
            .position(|page| page.iter().any(|l| l == "Contents"))
            .unwrap();
        assert_eq!(list, usize::from(title.is_some()), "{pages:?}");
        // The body starts after the page of the list.
        let body = &pages[list + 1..];
        assert!(body[0].contains(&"First part".to_string()), "{pages:?}");
        let mut seen = 0;
        for name in ["First part", "Same name", "Run make C-1", "Same name"] {
            let squeeze = |s: &str| s.replace(' ', "");
            let mut found = body
                .iter()
                .enumerate()
                .flat_map(|(p, page)| page.iter().map(move |l| (p + list + 2, l)))
                .filter(|(_, l)| squeeze(l) == squeeze(name))
                .map(|(p, _)| p);
            let page = found
                .find(|p| *p >= seen)
                .unwrap_or_else(|| panic!("{name}: {pages:?}"));
            let line = format!("{}{page}", squeeze(name));
            assert!(
                pages[list].iter().any(|l| squeeze(l) == line),
                "{line}: {pages:?}"
            );
            // The second `Same name` is on a later page than the first.
            seen = if name == "Same name" { page + 1 } else { page };
        }
    }
}
