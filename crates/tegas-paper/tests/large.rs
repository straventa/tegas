//! The measurement behind bench/paper-compare.md. Ignored: it takes long.
//!
//! cargo test --release -p tegas-paper --test large -- --ignored --nocapture
//!
//! TEGAS_PAPER_HALF=tune|report, TEGAS_PAPER_SIZE=1 (a part of the full set),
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
    matches!(page.status, Status::Compared | Status::ComparedCoarse)
}

/// What one group, a sample in a theme, gives.
struct Quota {
    clean: usize,
    words: usize,
    punctuation: usize,
    pen: usize,
}

fn group(run: &Run, name: &str, theme: &str, quota: &Quota, seed: u64) {
    let source = gen::source(name);
    let Some(pdf) = gen::export(&source, theme) else {
        eprintln!("left out: {name} in {theme} does not export");
        return;
    };
    let count = gen::page_count(&pdf);
    let mut rng = Rng::new(seed);
    let sheets: Vec<Sheet> = (0..count).map(|p| gen::print(&pdf, p, PRINT)).collect();
    let small: Vec<Sheet> = (0..count).map(|p| gen::print(&pdf, p, 100)).collect();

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
    let mut single: Vec<(Edit, Change, usize, [f64; 4])> = Vec::new();
    for (kind, wanted) in kinds {
        let mut got = 0;
        for change in gen::edits(&source, kind, &mut rng)
            .into_iter()
            .take(wanted * 3 + 6)
        {
            if got == wanted {
                break;
            }
            let Some(other) =
                gen::export(&gen::apply(&source, std::slice::from_ref(&change)), theme)
            else {
                continue;
            };
            if gen::page_count(&other) != count {
                continue;
            }
            let mut places = Vec::new();
            for (p, original) in small.iter().enumerate() {
                let mut sheet = gen::print(&other, p, 100);
                gen::copy_code(&mut sheet, original, 100);
                if let Some(b) = gen::changed(original, &sheet, 100) {
                    places.push((p, b));
                }
            }
            // An edit that stays on its line; one that moves lines is easy.
            if let [(p, b)] = places[..] {
                if b[3] - b[1] <= 7.0 {
                    single.push((kind, change, p, b));
                    got += 1;
                }
            }
        }
    }
    let mut left = single;
    while !left.is_empty() {
        let p = left[0].2;
        let mut now: Vec<(Edit, Change, usize, [f64; 4])> = Vec::new();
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
        let Some(other) = gen::export(&gen::apply(&source, &changes), theme) else {
            continue;
        };
        if gen::page_count(&other) != count {
            continue;
        }
        let mut forged = gen::print(&other, p, PRINT);
        gen::copy_code(&mut forged, &sheets[p], PRINT);
        for (label, how) in CONDITIONS {
            let scan = gen::capture(&forged, PRINT, how, rng.below(4), &mut rng);
            let page = run.page(&pdf, &scan);
            for (kind, _, _, b) in &now {
                let class = if *kind == Edit::Punctuation {
                    "punctuation"
                } else {
                    "digit, letter, word"
                };
                let mut all = vec![class.to_string()];
                if *kind != Edit::Punctuation {
                    all.push(format!("of them {kind:?}"));
                }
                // The change in place, with nothing after it moved along.
                if b[2] - b[0] <= 6.0 {
                    all.push(format!("{class}, under 6 mm changed"));
                }
                let outcome = if !checked(&page) {
                    "not compared"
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

    // Another version of the document must not pass.
    if let Some(other) = gen::export(&format!("{source}\nOne more line.\n"), theme) {
        let scan = gen::capture(
            &gen::print(&other, 0, PRINT),
            PRINT,
            Capture::Scan,
            0,
            &mut rng,
        );
        let page = run.page(&pdf, &scan);
        run.count("any", "other version: tried");
        if checked(&page) {
            run.count("any", "other version: ACCEPTED");
        }
    }
}

#[test]
#[ignore = "the large measurement; see bench/paper-compare.md"]
fn measure() {
    assert!(gen::has_pdftoppm(), "pdftoppm is needed to measure");
    let var = |name: &str| std::env::var(name).ok();
    let tune = var("TEGAS_PAPER_HALF").as_deref() == Some("tune");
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
    let names: Vec<String> = stems
        .into_values()
        .enumerate()
        .filter(|(i, _)| (i % 2 == 0) == tune)
        .flat_map(|(_, v)| v)
        .collect();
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
        "half: {}, {} samples, {} sample-theme pairs, {:.0} s",
        if tune { "tune" } else { "report" },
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
