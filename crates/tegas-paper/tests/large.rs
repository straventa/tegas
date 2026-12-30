//! The measurement behind bench/paper-compare.md. Ignored: it takes long.
//!
//! cargo test --release -p tegas-paper --test large -- --ignored --nocapture
//!
//! TEGAS_PAPER_HALF=tune|report|fresh|fresh2 (documents of tests/fresh and fresh2), TEGAS_PAPER_SIZE=1 (a part of the full set),
//! TEGAS_PAPER_THREADS=4, TEGAS_PAPER_EVERY=1, TEGAS_PAPER_KEEP=DIR (marked pictures of failures).

mod gen;

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Instant;

use gen::{Capture, Change, Edit, Pen, Rng, Sheet};
use tegas_paper::{Kind, ScanPage, Status};

const THEMES: [&str; 11] = [
    "straventa@1.0",
    "formal@1.0",
    "paper@1.0",
    "form@1.0",
    "grid@1.0",
    "report@1.0",
    "technical@1.0",
    "guide@1.0",
    "bold@1.0",
    "ink-saver@1.0",
    "large-print@1.0",
];
const CONDITIONS: [(&str, Capture); 2] = [
    ("300 dpi scan", Capture::Scan),
    ("phone 262 dpi", Capture::Phone),
];
const PRINT: u32 = 600;

#[derive(Default)]
struct Tally(BTreeMap<String, u32>);
impl Tally {
    fn add(&mut self, key: String) {
        *self.0.entry(key).or_default() += 1;
    }
}

struct Run {
    tally: Mutex<Tally>,
    ms: Mutex<Vec<u128>>,
    keep: Option<std::path::PathBuf>,
}

impl Run {
    fn count(&self, condition: &str, what: &str) {
        self.tally
            .lock()
            .unwrap()
            .add(format!("{condition} | {what}"));
    }

    /// Compares, and keeps the time.
    fn page(&self, pdf: &[u8], scan: &[u8]) -> ScanPage {
        let t = Instant::now();
        let page = gen::compare(pdf, scan);
        self.ms.lock().unwrap().push(t.elapsed().as_millis());
        page
    }

    /// Keeps a few marked pictures of each kind of outcome.
    fn keep(&self, name: &str, page: &ScanPage) {
        let (Some(dir), Some(png)) = (&self.keep, &page.marked) else {
            return;
        };
        let n = std::fs::read_dir(dir).map_or(0, |d| {
            d.filter(|e| {
                e.as_ref()
                    .is_ok_and(|e| e.file_name().to_string_lossy().starts_with(name))
            })
            .count()
        });
        if n < 4 {
            let _ = std::fs::write(dir.join(format!("{name}-{n}.png")), png);
        }
    }
}

fn checked(page: &ScanPage) -> bool {
    matches!(
        page.status,
        Status::Compared | Status::ComparedCoarse | Status::DoesNotMatch
    )
}

/// Whether the page was not judged as a whole.
fn whole(page: &ScanPage) -> bool {
    page.regions
        .iter()
        .any(|r| r.kind == Kind::Unclear && r.width > 200.0 && r.height > 270.0)
}

/// What one group, a sample in a theme, gives.
struct Quota {
    clean: usize,
    words: usize,
    punctuation: usize,
    pen: usize,
    /// Removed lines, swapped names and margin text, each.
    other: usize,
}

fn group(run: &Run, name: &str, theme: &str, quota: &Quota, seed: u64) {
    let source = gen::source(name);
    let Some(doc) = gen::export(&source, theme) else {
        eprintln!("left out: {name} in {theme} does not export");
        return;
    };
    let pdf = doc.pdf.clone();
    let count = gen::page_count(&pdf);
    let mut rng = Rng::new(seed);
    let sheets: Vec<Sheet> = (0..count).map(|p| gen::print(&pdf, p, PRINT)).collect();
    let small: Vec<Sheet> = (0..count).map(|p| gen::print(&pdf, p, 100)).collect();
    let runs: Vec<_> = (0..count).map(|p| gen::text_runs(&pdf, p)).collect();

    for i in 0..quota.clean {
        let p = (seed as usize + i) % count;
        for (label, how) in CONDITIONS {
            let scan = gen::capture(&sheets[p], PRINT, how, rng.below(4), &mut rng);
            let page = run.page(&pdf, &scan);
            run.count(label, "clean: pages");
            if !checked(&page) {
                run.count(label, "clean: not compared");
                run.keep("clean-not-compared", &page);
                continue;
            }
            if gen::has(&page.regions, Kind::Unclear) {
                run.keep("clean-unclear", &page);
            }
            if whole(&page) {
                run.count(label, "clean: Unclear as a whole");
            }
            if page.status == Status::DoesNotMatch {
                run.count(label, "clean: DoesNotMatch");
                run.keep("clean-does-not-match", &page);
            }
            for (kind, what) in [
                (Kind::Different, "clean: with a false Different"),
                (Kind::Added, "clean: with a false Added"),
                (Kind::Unclear, "clean: with Unclear"),
            ] {
                if gen::has(&page.regions, kind) {
                    run.count(label, what);
                    if kind == Kind::Different {
                        run.count(label, &format!("false by theme: {theme}"));
                        run.keep("clean-false-different", &page);
                    }
                }
            }
        }
    }

    // Edits: each alone to find where it shows, then a few on one sheet.
    let kinds = [
        (Edit::Digit, quota.words.div_ceil(3)),
        (Edit::Letter, quota.words.div_ceil(3)),
        (Edit::Word, quota.words.div_ceil(3)),
        (Edit::Punctuation, quota.punctuation),
    ];
    // Kind, change, page, box of all differing pixels, box of the changed
    // letters, and whether nothing after them moved.
    type Single = (Edit, Change, usize, [f64; 4], [f64; 4], bool);
    let mut single: Vec<Single> = Vec::new();
    for (kind, wanted) in kinds {
        let mut got = 0;
        for change in gen::edits(&source, kind, &mut rng)
            .into_iter()
            .take(wanted * 3 + 6)
        {
            if got == wanted {
                break;
            }
            let edited = gen::apply(&source, std::slice::from_ref(&change));
            let Some(other) = gen::forge(&edited, theme, &doc) else {
                continue;
            };
            if gen::page_count(&other) != count {
                continue;
            }
            let mut places = Vec::new();
            // At the resolution of the print: a full stop is 1 pixel at 100 dpi.
            // Which page changed is seen at 100 dpi, at a low threshold.
            for (p, original) in sheets.iter().enumerate() {
                if gen::changed_by(&small[p], &gen::print(&other, p, 100), 100, 20).is_none() {
                    continue;
                }
                let sheet = gen::print(&other, p, PRINT);
                if let Some(b) = gen::changed(original, &sheet, PRINT) {
                    places.push((p, b, sheet));
                }
            }
            match &places[..] {
                [] => run.count("any", "edits dropped: no visible change"),
                // An edit that stays on its line; one that moves lines is easy.
                [(p, b, sheet)] if b[3] - b[1] <= 7.0 => {
                    let (letters, still) = gen::letters(&sheets[*p], sheet, PRINT, *b);
                    single.push((kind, change, *p, *b, letters, still));
                    got += 1;
                }
                _ => run.count("any", "edits dropped: more than one line"),
            }
        }
    }
    let mut left = single;
    while !left.is_empty() {
        let p = left[0].2;
        let mut now: Vec<Single> = Vec::new();
        left.retain(|e| {
            let fits = e.2 == p
                && now.len() < 6
                && now
                    .iter()
                    .all(|n| (e.3[1] - n.3[3]).max(n.3[1] - e.3[3]) > 9.0)
                && now
                    .iter()
                    .all(|n| e.1 .0 + e.1 .1 < n.1 .0 || n.1 .0 + n.1 .1 < e.1 .0);
            if fits {
                now.push(e.clone());
            }
            !fits
        });
        let changes: Vec<Change> = now.iter().map(|e| e.1.clone()).collect();
        // A batch that is not tried is counted, edit by edit.
        let drop = |why: &str| now.iter().for_each(|_| run.count("any", why));
        let Some(other) = gen::forge(&gen::apply(&source, &changes), theme, &doc) else {
            drop("edits dropped: batch did not export");
            continue;
        };
        if gen::page_count(&other) != count {
            drop("edits dropped: batch changed the page count");
            continue;
        }
        let forged = gen::print(&other, p, PRINT);
        for (label, how) in CONDITIONS {
            let scan = gen::capture(&forged, PRINT, how, rng.below(4), &mut rng);
            let page = run.page(&pdf, &scan);
            for (kind, _, _, _, b, still) in &now {
                let size = gen::size_at(&runs[p], *b);
                let class = if *kind == Edit::Punctuation {
                    "punctuation"
                } else {
                    "digit, letter, word"
                };
                // Text under 9 pt is counted apart.
                let class = if size < 8.95 {
                    format!("small text, {class}")
                } else {
                    class.to_string()
                };
                let mut all = vec![class.clone()];
                if *kind != Edit::Punctuation && size >= 8.95 {
                    all.push(format!("of them {kind:?}"));
                }
                // Nothing after the change moved along.
                if *still {
                    all.push(format!("{class}, same line length"));
                }
                let outcome = if !checked(&page) {
                    "not compared"
                } else if page.status == Status::DoesNotMatch {
                    "page does not match"
                } else if whole(&page) {
                    "page unclear"
                } else if gen::over(&page.regions, *b, &[Kind::Different, Kind::Covered]) {
                    "different"
                } else if gen::over(&page.regions, *b, &[Kind::Added]) {
                    "added only"
                } else if gen::over(&page.regions, *b, &[Kind::Unclear]) {
                    "unclear only"
                } else {
                    "missed"
                };
                for what in all {
                    run.count(label, &format!("edit: {what}: total"));
                    run.count(label, &format!("edit: {what}: {outcome}"));
                }
                if outcome == "missed" {
                    run.count(label, &format!("missed by theme: {theme}"));
                    eprintln!(
                        "missed {label} {name} {theme} page {} at {b:.1?} {kind:?}",
                        p + 1
                    );
                    run.keep("edit-missed", &page);
                } else {
                    run.keep("edit-found", &page);
                }
            }
        }
    }

    for i in 0..quota.pen {
        let n = seed as usize / 2 + i;
        let p = n % count;
        let kind = [Pen::Blank, Pen::OverPrint, Pen::Blank, Pen::Stamp][n % 4];
        let mut sheet = sheets[p].clone();
        let Some(place) = gen::pen(&mut sheet, PRINT, kind, n / 4 % 2 == 0, &mut rng) else {
            continue;
        };
        for (label, how) in CONDITIONS {
            let scan = gen::capture(&sheet, PRINT, how, rng.below(4), &mut rng);
            let page = run.page(&pdf, &scan);
            if !checked(&page) {
                run.count(label, "pen: not compared");
                continue;
            }
            if kind == Pen::Blank {
                run.count(label, "pen on blank: pages");
                if gen::over(&page.regions, place, &[Kind::Added]) {
                    run.count(label, "pen on blank: reported Added");
                }
                if gen::has(&page.regions, Kind::Different) {
                    run.count(label, "pen on blank: a Different on the page");
                    run.keep("pen-blank-different", &page);
                } else {
                    run.keep("pen-blank-ok", &page);
                }
            } else {
                let what = format!("{kind:?} on print");
                run.count(label, &format!("pen: {what}: total"));
                if gen::over(&page.regions, place, &[Kind::Covered, Kind::Different]) {
                    run.count(label, &format!("pen: {what}: covered or different"));
                    run.keep("pen-over-ok", &page);
                } else {
                    run.keep("pen-over-missed", &page);
                }
            }
        }
    }

    // Removed lines and swapped names, made in the source.
    let removed: Vec<Vec<Change>> = gen::removable_lines(&source, &mut rng)
        .into_iter()
        .map(|c| vec![c])
        .collect();
    let swapped: Vec<Vec<Change>> = gen::name_swaps(&source, &mut rng)
        .into_iter()
        .map(Vec::from)
        .collect();
    for (what, tries) in [("removed line", removed), ("swapped names", swapped)] {
        let mut got = 0;
        for changes in tries.into_iter().take(quota.other * 4) {
            if got == quota.other {
                break;
            }
            let Some(other) = gen::forge(&gen::apply(&source, &changes), theme, &doc) else {
                continue;
            };
            if gen::page_count(&other) != count {
                continue;
            }
            let found = (0..count).find_map(|p| {
                let sheet = gen::print(&other, p, 100);
                let bands = gen::changed_bands(&small[p], &sheet, 100);
                (!bands.is_empty()).then_some((p, bands))
            });
            let Some((p, bands)) = found else {
                continue;
            };
            got += 1;
            let forged = gen::print(&other, p, PRINT);
            for (label, how) in CONDITIONS {
                let scan = gen::capture(&forged, PRINT, how, rng.below(4), &mut rng);
                let page = run.page(&pdf, &scan);
                let marked = bands
                    .iter()
                    .filter(|b| gen::over(&page.regions, **b, &[Kind::Different, Kind::Covered]))
                    .count();
                let outcome = if !checked(&page) {
                    "not compared"
                } else if page.status == Status::DoesNotMatch {
                    "page does not match"
                } else if whole(&page) {
                    "page unclear"
                } else if marked == bands.len() {
                    "different"
                } else if marked > 0 {
                    "different in part"
                } else if bands
                    .iter()
                    .any(|b| gen::over(&page.regions, *b, &[Kind::Added, Kind::Unclear]))
                {
                    "added or unclear only"
                } else {
                    run.keep("edit-missed", &page);
                    "missed"
                };
                run.count(label, &format!("{what}: total"));
                run.count(label, &format!("{what}: {outcome}"));
            }
        }
    }

    for i in 0..quota.other {
        let p = (seed as usize + i) % count;
        let mut sheet = sheets[p].clone();
        let Some(place) = gen::margin_text(&mut sheet, PRINT, &mut rng) else {
            continue;
        };
        for (label, how) in CONDITIONS {
            let scan = gen::capture(&sheet, PRINT, how, rng.below(4), &mut rng);
            let page = run.page(&pdf, &scan);
            let outcome = if !checked(&page) {
                "not compared"
            } else if gen::over(
                &page.regions,
                place,
                &[Kind::Added, Kind::Different, Kind::Covered],
            ) {
                "marked"
            } else {
                run.keep("edit-missed", &page);
                "missed"
            };
            run.count(label, "margin text: total");
            run.count(label, &format!("margin text: {outcome}"));
        }
    }

    // Light and lighter additions, a side that is cut off, and a change on a
    // page that also has a long pen stroke.
    // Once for each pair is enough of these.
    {
        let p = seed as usize % count;
        for what in ["grey #A8", "grey #C0", "white on dark", "pale pen"] {
            let mut sheet = sheets[p].clone();
            let place = match what {
                "grey #A8" => gen::grey_text(&mut sheet, PRINT, 0xa8, &mut rng),
                "grey #C0" => gen::grey_text(&mut sheet, PRINT, 0xc0, &mut rng),
                "white on dark" => gen::white_on_dark(&mut sheet, PRINT, &mut rng),
                _ => {
                    let place = gen::pen(&mut sheet, PRINT, Pen::Blank, false, &mut rng);
                    gen::fade(&mut sheet, &sheets[p], 0xb0);
                    place
                }
            };
            let Some(place) = place else {
                continue;
            };
            for (label, how) in CONDITIONS {
                let scan = gen::capture(&sheet, PRINT, how, rng.below(4), &mut rng);
                let page = run.page(&pdf, &scan);
                run.count(label, &format!("added {what}: total"));
                if checked(&page)
                    && !whole(&page)
                    && gen::over(
                        &page.regions,
                        place,
                        &[Kind::Added, Kind::Different, Kind::Covered],
                    )
                {
                    run.count(label, &format!("added {what}: marked"));
                } else {
                    run.keep("added-missed", &page);
                }
            }
        }
        for (label, how) in CONDITIONS {
            let scan = gen::capture(&sheets[p], PRINT, how, 0, &mut rng);
            let page = run.page(&pdf, &gen::crop_left(&scan, 15.0));
            run.count(label, "cropped side: total");
            if !checked(&page)
                || gen::over(&page.regions, [5.0, 20.0, 9.0, 277.0], &[Kind::Unclear])
            {
                run.count(label, "cropped side: reported");
            }
        }
    }
    for change in gen::edits(&source, Edit::Digit, &mut rng)
        .into_iter()
        .take(1)
    {
        let Some(other) = gen::forge(&gen::apply(&source, &[change]), theme, &doc) else {
            continue;
        };
        if gen::page_count(&other) != count {
            continue;
        }
        let found = (0..count).find_map(|p| {
            let sheet = gen::print(&other, p, PRINT);
            let band = gen::changed(&sheets[p], &sheet, PRINT)?;
            Some((p, band, sheet))
        });
        let Some((p, band, mut sheet)) = found else {
            continue;
        };
        let place = gen::letters(&sheets[p], &sheet, PRINT, band).0;
        if place[0] < 35.0 || place[3] > 260.0 || band[3] - band[1] > 7.0 {
            continue;
        }
        gen::margin_stroke(&mut sheet, PRINT);
        for (label, how) in CONDITIONS {
            let scan = gen::capture(&sheet, PRINT, how, rng.below(4), &mut rng);
            let page = run.page(&pdf, &scan);
            run.count(label, "edit far from a pen stroke: total");
            if page.status == Status::DoesNotMatch {
                run.count(label, "edit far from a pen stroke: page does not match");
            } else if gen::over(&page.regions, place, &[Kind::Different]) {
                run.count(label, "edit far from a pen stroke: Different");
            }
        }
    }

    // Another version of the document must not pass, and by its code.
    if let Some(other) = gen::export(&format!("{source}\nOne more line.\n"), theme) {
        let other = other.pdf;
        let scan = gen::capture(
            &gen::print(&other, 0, PRINT),
            PRINT,
            Capture::Scan,
            0,
            &mut rng,
        );
        let page = run.page(&pdf, &scan);
        run.count("any", "other version: tried");
        match page.status {
            Status::Foreign => run.count("any", "other version: rejected by its code"),
            _ if checked(&page) => run.count("any", "other version: ACCEPTED"),
            _ => run.count("any", "other version: not compared"),
        }
    }
}

#[test]
#[ignore = "the large measurement; see bench/paper-compare.md"]
fn measure() {
    assert!(gen::has_pdftoppm(), "pdftoppm is needed to measure");
    let var = |name: &str| std::env::var(name).ok();
    let half = var("TEGAS_PAPER_HALF").unwrap_or_else(|| "report".into());
    assert!(["tune", "report", "fresh", "fresh2"].contains(&half.as_str()));
    let tune = half == "tune";
    let size: f64 = var("TEGAS_PAPER_SIZE")
        .and_then(|s| s.parse().ok())
        .unwrap_or(1.0);
    let threads: usize = var("TEGAS_PAPER_THREADS")
        .and_then(|s| s.parse().ok())
        .unwrap_or(4);
    let keep = var("TEGAS_PAPER_KEEP").map(std::path::PathBuf::from);
    if let Some(dir) = &keep {
        std::fs::create_dir_all(dir).expect("the folder");
    }

    // Halves by document: the two languages of one stay together.
    let mut stems: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for name in gen::samples() {
        let stem = name
            .trim_end_matches("-en")
            .trim_end_matches("-id")
            .to_string();
        stems.entry(stem).or_default().push(name);
    }
    let names: Vec<String> = if half.starts_with("fresh") {
        gen::fresh(&half)
    } else {
        stems
            .into_values()
            .enumerate()
            .filter(|(i, _)| (i % 2 == 0) == tune)
            .flat_map(|(_, v)| v)
            .collect()
    };
    // Every sample in five themes, so that each theme comes about ten times.
    let groups: Vec<(String, &str)> = names
        .iter()
        .enumerate()
        .flat_map(|(i, n)| (0..5).map(move |j| (n.clone(), THEMES[(i * 5 + j) % THEMES.len()])))
        .collect();
    // TEGAS_PAPER_EVERY=3 takes a third of them, to try a setting quickly.
    let every: usize = var("TEGAS_PAPER_EVERY")
        .and_then(|s| s.parse().ok())
        .unwrap_or(1)
        .max(1);
    let groups: Vec<(String, &str)> = groups.into_iter().step_by(every).collect();
    // Somewhat over the counts wanted, for the pages and edits that fall out.
    let each = |total: f64| (total * size / groups.len() as f64).ceil() as usize;
    let quota = Quota {
        clean: each(560.0),
        words: each(1200.0),
        punctuation: each(620.0),
        pen: each(300.0),
        other: each(200.0),
    };
    let run = Run {
        tally: Mutex::default(),
        ms: Mutex::default(),
        keep,
    };
    let next = AtomicUsize::new(0);
    let started = Instant::now();
    std::thread::scope(|scope| {
        for _ in 0..threads.clamp(1, 4) {
            scope.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some((name, theme)) = groups.get(i) else {
                    break;
                };
                let seed = i as u64 * 2 + u64::from(tune);
                group(&run, name, theme, &quota, seed);
                eprintln!(
                    "{}/{} {name} {theme} {:.0} s",
                    i + 1,
                    groups.len(),
                    started.elapsed().as_secs_f64()
                );
            });
        }
    });
    let mut ms = run.ms.into_inner().unwrap();
    ms.sort_unstable();
    println!(
        "half: {half}, {} samples, {} sample-theme pairs, {:.0} s",
        names.len(),
        groups.len(),
        started.elapsed().as_secs_f64()
    );
    println!(
        "compare: {} pages, median {} ms, 95th {} ms",
        ms.len(),
        ms[ms.len() / 2],
        ms[ms.len() * 95 / 100]
    );
    for (key, n) in run.tally.into_inner().unwrap().0 {
        println!("{key} = {n}");
    }
}
