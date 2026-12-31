//! Made-up paper: exports a sample, puts a page code on it, has it "printed"
//! and then scanned or photographed. All of it is seeded.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use tegas_paper::{Kind, Limits, Region, ScanPage};

pub const MM: f64 = 300.0 / 25.4;

pub struct Rng(u64);
impl Rng {
    pub fn new(seed: u64) -> Rng {
        let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        for _ in 0..8 {
            r.next();
        }
        r
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    /// From 0 to under 1.
    pub fn f(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    pub fn range(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.f()
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    fn normal(&mut self) -> f64 {
        (-2.0 * (1.0 - self.f()).ln()).sqrt() * (std::f64::consts::TAU * self.f()).cos()
    }
}

pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The names of the made-up samples, in order.
pub fn samples() -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(root().join("conformance/samples"))
        .expect("the samples")
        .filter_map(|e| {
            let p = e.ok()?.path();
            (p.extension()? == "tegas").then(|| p.file_stem()?.to_str().map(str::to_string))?
        })
        .collect();
    out.sort();
    out
}

/// The made-up documents of `tests/fresh` or `tests/fresh2`, which no setting
/// was tuned on.
pub fn fresh(folder: &str) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join(folder),
    )
    .expect("the fresh documents")
    .filter_map(|e| {
        let p = e.ok()?.path();
        (p.extension()? == "tegas").then(|| p.file_stem()?.to_str().map(str::to_string))?
    })
    .collect();
    out.sort();
    out
}

pub fn source(name: &str) -> String {
    let fresh = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/fresh/{name}.tegas"));
    std::fs::read_to_string(fresh)
        .or_else(|_| {
            std::fs::read_to_string(
                Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/fresh2/{name}.tegas")),
            )
        })
        .or_else(|_| {
            std::fs::read_to_string(root().join(format!("conformance/samples/{name}.tegas")))
        })
        .expect("a sample")
}

/// A document as exported: its PDF, and the hash its page code says.
pub struct Doc {
    pub pdf: Vec<u8>,
    code: [u8; 32],
}

/// The PDF of a document in a theme, asked for a page code. `None` when it does
/// not export.
pub fn export(source: &str, theme_id: &str) -> Option<Doc> {
    render(source, theme_id, None)
}

/// An edited source with the page code of `original` on its pages, as a forger
/// who copies the page would have it.
pub fn forge(source: &str, theme_id: &str, original: &Doc) -> Option<Vec<u8>> {
    render(source, theme_id, Some(original.code)).map(|d| d.pdf)
}

fn render(source: &str, theme_id: &str, copied: Option<[u8; 32]>) -> Option<Doc> {
    let source = source.replacen("\n---\n", "\npage-code: yes\n---\n", 1);
    let profiles = |id: &str| std::fs::read(root().join(format!("profiles/{id}.json"))).ok();
    let samples = root().join("conformance/samples");
    let mut options = tegas_core::Options {
        profiles: &profiles,
        attachments: &[],
        baseline: None,
    };
    let first = tegas_core::check(source.as_bytes(), &options);
    let mut files = BTreeMap::new();
    for name in first.document.as_ref()?.referenced_files() {
        // A sample may name a file that the folder does not hold: any picture
        // stands in for it.
        let bytes = std::fs::read(samples.join(&name))
            .or_else(|_| std::fs::read(root().join("crates/tegas-office/tests/data/picture.png")));
        files.insert(name, bytes.expect("the stand-in picture"));
    }
    let names: Vec<String> = files.keys().cloned().collect();
    options.attachments = &names;
    let report = tegas_core::check(source.as_bytes(), &options);
    if report.has_errors() {
        eprintln!("{:?}", report.diagnostics);
        return None;
    }
    let bytes = tegas_theme::builtin_theme(theme_id)?;
    let text = std::str::from_utf8(bytes).ok()?;
    let theme = tegas_theme::Theme::parse(theme_id, text.as_bytes())
        .map_err(|e| eprintln!("{e}"))
        .ok()?;
    let code = tegas_core::page_code::page_code(
        source.as_bytes(),
        &report,
        &profiles,
        theme_id,
        bytes,
        &files,
    )?;
    let stamp = tegas_render::Stamp {
        year: 2026,
        month: 1,
        day: 2,
        hour: 3,
        minute: 4,
        second: 5,
        id: "paper".into(),
        page_code: Some(copied.unwrap_or(code)),
    };
    let pdf = tegas_render::render_pdf(&report, &theme, &files, &stamp)
        .map_err(|e| eprintln!("{e}"))
        .ok()?;
    Some(Doc { pdf, code })
}

/// A page as printed: RGB.
#[derive(Clone)]
pub struct Sheet {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}

pub fn page_count(pdf: &[u8]) -> usize {
    lopdf::Document::load_mem(pdf)
        .expect("a PDF")
        .get_pages()
        .len()
}

pub fn has_pdftoppm() -> bool {
    Command::new("pdftoppm").arg("-v").output().is_ok()
}

/// Draws a page with a second renderer, so that the test does not compare
/// hayro with itself. Without pdftoppm, hayro has to do.
pub fn print(pdf: &[u8], page: usize, dpi: u32) -> Sheet {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    if !has_pdftoppm() {
        return hayro_print(pdf, page, dpi);
    }
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let stem = std::env::temp_dir().join(format!("tegas-paper-{}-{n}", std::process::id()));
    let file = stem.with_extension("pdf");
    std::fs::write(&file, pdf).expect("a temporary file");
    let p = (page + 1).to_string();
    let ok = Command::new("pdftoppm")
        .args(["-r", &dpi.to_string(), "-f", &p, "-l", &p, "-singlefile"])
        .arg(&file)
        .arg(&stem)
        .status()
        .expect("pdftoppm runs")
        .success();
    assert!(ok, "pdftoppm failed");
    let out = stem.with_extension("ppm");
    let data = std::fs::read(&out).expect("its picture");
    let _ = std::fs::remove_file(&file);
    let _ = std::fs::remove_file(&out);
    // P6, width, height, 255, each on a line.
    let mut lines = data.splitn(4, |&b| b == b'\n');
    assert_eq!(lines.next(), Some(&b"P6"[..]));
    let size = std::str::from_utf8(lines.next().expect("a size")).expect("text");
    let (w, h) = size.split_once(' ').expect("two numbers");
    lines.next();
    Sheet {
        w: w.parse().expect("a width"),
        h: h.parse().expect("a height"),
        px: lines.next().expect("pixels").to_vec(),
    }
}

fn hayro_print(pdf: &[u8], page: usize, dpi: u32) -> Sheet {
    use hayro::vello_cpu::color::palette::css::WHITE;
    let pdf = hayro::hayro_syntax::Pdf::new(pdf.to_vec()).expect("a PDF");
    let s = dpi as f32 / 72.0;
    let settings = hayro::RenderSettings {
        x_scale: s,
        y_scale: s,
        bg_color: WHITE,
        ..Default::default()
    };
    let map = hayro::render(
        &pdf.pages()[page],
        &hayro::RenderCache::new(),
        &Default::default(),
        &settings,
    );
    Sheet {
        w: map.width() as usize,
        h: map.height() as usize,
        px: map
            .data_as_u8_slice()
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|c| [c[0], c[1], c[2]])
            .collect(),
    }
}

/// Where two prints of a page differ, as a box in mm; `None` when they do not.
pub fn changed(a: &Sheet, b: &Sheet, dpi: u32) -> Option<[f64; 4]> {
    changed_by(a, b, dpi, 90)
}

/// [`changed`], counting a pixel whose red differs by more than `least`.
pub fn changed_by(a: &Sheet, b: &Sheet, dpi: u32, least: u8) -> Option<[f64; 4]> {
    if (a.w, a.h) != (b.w, b.h) {
        return None;
    }
    let mut out: Option<[f64; 4]> = None;
    let k = dpi as f64 / 25.4;
    for i in 0..a.w * a.h {
        if a.px[i * 3].abs_diff(b.px[i * 3]) > least {
            let (x, y) = ((i % a.w) as f64 / k, (i / a.w) as f64 / k);
            let o = out.get_or_insert([x, y, x, y]);
            *o = [o[0].min(x), o[1].min(y), o[2].max(x), o[3].max(y)];
        }
    }
    out
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Edit {
    Digit,
    Letter,
    Word,
    Punctuation,
}

/// A change of the source: at a byte, so many bytes, become this.
pub type Change = (usize, usize, String);

/// The source with changes that do not overlap.
pub fn apply(source: &str, changes: &[Change]) -> String {
    let mut sorted = changes.to_vec();
    sorted.sort_by_key(|c| std::cmp::Reverse(c.0));
    let mut out = source.to_string();
    for (at, n, new) in sorted {
        out.replace_range(at..at + n, &new);
    }
    out
}

/// Every place in the body where `kind` of edit can be made. The front matter, table rules and the marks of the format are left
/// alone.
pub fn edits(source: &str, kind: Edit, rng: &mut Rng) -> Vec<Change> {
    let body = source
        .match_indices("\n---\n")
        .next()
        .map_or(0, |(i, _)| i + 5);
    let mut spots: Vec<(usize, usize, String)> = Vec::new();
    let mut at = body;
    for line in source[body..].split_inclusive('\n') {
        let start = at;
        at += line.len();
        let t = line.trim_start();
        if t.starts_with(['#', ':', '!', '`', '{', '$'])
            || t.starts_with("|-")
            || t.starts_with("| -")
        {
            continue;
        }
        // Spans in braces, brackets and parentheses name things.
        let mut depth = 0;
        let mut plain = vec![false; line.len()];
        for (i, c) in line.char_indices() {
            match c {
                '{' | '[' | '(' | '<' | '`' if c != '`' || depth == 0 => depth += 1,
                '}' | ']' | ')' | '>' | '`' => depth -= 1,
                _ => plain[i] = depth == 0,
            }
        }
        let bytes = line.as_bytes();
        match kind {
            Edit::Digit => {
                // Not the number of a list item.
                let skip = t
                    .find(". ")
                    .filter(|&i| t[..i].bytes().all(|b| b.is_ascii_digit()));
                let skip = skip.map_or(0, |i| line.len() - t.len() + i);
                for (i, &b) in bytes.iter().enumerate().skip(skip) {
                    if plain[i] && b.is_ascii_digit() {
                        let pairs = *b"7888968138";
                        let new = pairs[(b - b'0') as usize];
                        let new = if new == b { b'3' } else { new };
                        spots.push((start + i, 1, (new as char).to_string()));
                    }
                }
            }
            Edit::Letter => {
                for i in 1..bytes.len().saturating_sub(1) {
                    let b = bytes[i];
                    if plain[i]
                        && b.is_ascii_lowercase()
                        && bytes[i - 1].is_ascii_alphabetic()
                        && bytes[i + 1].is_ascii_alphabetic()
                    {
                        let new = match b {
                            b'a' => "o",
                            b'e' => "c",
                            b'i' => "l",
                            b'o' => "a",
                            b'n' => "r",
                            b'r' => "n",
                            b'u' => "v",
                            b't' => "f",
                            _ => "e",
                        };
                        if new.as_bytes()[0] != b {
                            spots.push((start + i, 1, new.to_string()));
                        }
                    }
                }
            }
            Edit::Word => {
                let mut i = 0;
                for word in line.split_inclusive(|c: char| !c.is_ascii_alphabetic()) {
                    let n = word
                        .trim_end_matches(|c: char| !c.is_ascii_alphabetic())
                        .len();
                    if n >= 4 && plain[i..i + n].iter().all(|&p| p) {
                        let others = [
                            "dan", "atas", "lain", "tidak", "hanya", "shall", "never", "every",
                            "other", "monthly", "sebagian",
                        ];
                        let pick = others
                            .iter()
                            .filter(|w| w.len().abs_diff(n) <= 2)
                            .collect::<Vec<_>>();
                        if !pick.is_empty() {
                            let new = pick[rng.below(pick.len())];
                            if !word.starts_with(new) {
                                spots.push((start + i, n, new.to_string()));
                            }
                        }
                    }
                    i += word.len();
                }
            }
            Edit::Punctuation => {
                for i in 1..bytes.len() {
                    let b = bytes[i];
                    let next = bytes.get(i + 1).copied().unwrap_or(b'\n');
                    let word = bytes[i - 1].is_ascii_alphanumeric();
                    if !plain[i]
                        || !word
                        || !(next == b' ' || next == b'\n' || next.is_ascii_digit())
                    {
                        continue;
                    }
                    // A comma or full stop removed, changed into the other, or
                    // a comma added.
                    match b {
                        b',' => spots.push((start + i, 1, [".", ""][rng.below(2)].to_string())),
                        b'.' if next != b'\n' || rng.f() < 0.7 => {
                            if !t[..line.len() - t.len() + 1]
                                .bytes()
                                .all(|c| c.is_ascii_digit())
                            {
                                spots.push((start + i, 1, [",", ""][rng.below(2)].to_string()))
                            }
                        }
                        b' ' if rng.f() < 0.15 => spots.push((start + i, 0, ",".to_string())),
                        _ => {}
                    }
                }
            }
        }
    }
    // A seeded shuffle, so that the edits are spread over the document.
    for i in (1..spots.len()).rev() {
        spots.swap(i, rng.below(i + 1));
    }
    spots
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Pen {
    /// A signature on blank paper.
    Blank,
    /// A stroke through a line of print.
    OverPrint,
    /// A round stamp over print.
    Stamp,
}

/// Draws with a pen or stamp on a sheet printed at `dpi`, in blue or black.
/// Gives the box of what was drawn, in mm.
pub fn pen(sheet: &mut Sheet, dpi: u32, kind: Pen, blue: bool, rng: &mut Rng) -> Option<[f64; 4]> {
    let k = dpi as f64 / 25.4;
    let colour = if blue { [30, 55, 165] } else { [28, 28, 30] };
    let (w, h) = (sheet.w, sheet.h);
    let dark = |s: &Sheet, x: usize, y: usize| {
        let p = &s.px[(y * w + x) * 3..][..3];
        p.iter().any(|&v| v < 128)
    };
    let area_dark = |s: &Sheet, x0: f64, y0: f64, x1: f64, y1: f64| {
        let mut n = 0;
        for y in ((y0 * k) as usize..(y1 * k) as usize).step_by(3) {
            for x in ((x0 * k) as usize..(x1 * k) as usize).step_by(3) {
                n += (x < w && y < h && dark(s, x, y)) as usize;
            }
        }
        n
    };
    let area_light = |s: &Sheet, x0: f64, y0: f64, x1: f64, y1: f64| {
        let mut n = 0;
        for y in ((y0 * k) as usize..(y1 * k) as usize).step_by(3) {
            for x in ((x0 * k) as usize..(x1 * k) as usize).step_by(3) {
                n += (x < w && y < h && !dark(s, x, y)) as usize;
            }
        }
        n
    };
    // Where, in mm.
    let (ox, oy) = (0..4000).find_map(|_| {
        let x = rng.range(25.0, w as f64 / k - 70.0);
        let y = rng.range(30.0, h as f64 / k - 60.0);
        let fits = match kind {
            Pen::Blank => area_dark(sheet, x - 3.0, y - 9.0, x + 39.0, y + 9.0) == 0,
            Pen::OverPrint => {
                area_dark(sheet, x, y - 0.7, x + 14.0, y + 0.7) > 40
                    && area_light(sheet, x, y - 0.7, x + 14.0, y + 0.7) > 40
            }
            Pen::Stamp => area_dark(sheet, x - 8.0, y - 8.0, x + 8.0, y + 8.0) > 150,
        };
        fits.then_some((x, y))
    })?;
    let mut bb = [f64::MAX, f64::MAX, 0.0, 0.0];
    let mut line = |sheet: &mut Sheet, a: (f64, f64), b: (f64, f64), r: f64| {
        let n = ((b.0 - a.0).hypot(b.1 - a.1) * k) as usize + 1;
        for s in 0..=n {
            let t = s as f64 / n as f64;
            let (x, y) = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
            let (px, py, pr) = ((x * k) as i64, (y * k) as i64, (r * k) as i64);
            for j in -pr..=pr {
                for i in -pr..=pr {
                    let (u, v) = (px + i, py + j);
                    if i * i + j * j <= pr * pr
                        && u >= 0
                        && v >= 0
                        && (u as usize) < w
                        && (v as usize) < h
                    {
                        let at = (v as usize * w + u as usize) * 3;
                        // Ink over toner leaves the toner.
                        for c in 0..3 {
                            sheet.px[at + c] = sheet.px[at + c].min(colour[c]);
                        }
                    }
                }
            }
            bb = [
                bb[0].min(x - r),
                bb[1].min(y - r),
                bb[2].max(x + r),
                bb[3].max(y + r),
            ];
        }
    };
    let (p1, p2) = (rng.range(0.0, 6.0), rng.range(0.0, 6.0));
    match kind {
        Pen::Blank | Pen::OverPrint => {
            let blank = kind == Pen::Blank;
            let (len, amp, steps) = if blank {
                (36.0, 5.5, 120)
            } else {
                (14.0, 0.8, 60)
            };
            let at = |t: f64| {
                if blank {
                    (
                        ox + len * t + 2.5 * (t * 23.0 + p1).sin(),
                        oy + amp * (t * 17.0 + p2).sin() * (0.4 + 0.6 * (t * 5.0 + p1).sin().abs()),
                    )
                } else {
                    (ox + len * t, oy + amp * (t * 9.0 + p1).sin())
                }
            };
            for s in 0..steps {
                line(
                    sheet,
                    at(s as f64 / steps as f64),
                    at((s + 1) as f64 / steps as f64),
                    0.23,
                );
            }
        }
        Pen::Stamp => {
            for radius in [11.0, 8.0] {
                let at = |i: usize| {
                    let a = i as f64 / 90.0 * std::f64::consts::TAU;
                    (ox + radius * a.cos(), oy + radius * a.sin())
                };
                for i in 0..90 {
                    line(sheet, at(i), at(i + 1), 0.35);
                }
            }
            for i in 0..14 {
                let x = ox - 6.5 + i as f64;
                line(sheet, (x, oy - 1.5), (x + 0.6, oy + 1.5), 0.25);
            }
        }
    }
    Some(bb)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Capture {
    /// A flat scanner at 300 dpi.
    Scan,
    /// A phone at 250 dpi: slant, a slight bend and uneven light.
    Phone,
    /// A scanner at 200 dpi.
    Scan200,
    /// Too coarse to check.
    Scan120,
}

/// The sheet as a JPEG of a scan or photo, turned by `turns` quarter turns.
pub fn capture(
    sheet: &Sheet,
    sheet_dpi: u32,
    how: Capture,
    turns: usize,
    rng: &mut Rng,
) -> Vec<u8> {
    let phone = how == Capture::Phone;
    let dpi = match how {
        Capture::Scan => 300.0,
        Capture::Phone => 262.0,
        Capture::Scan200 => 200.0,
        Capture::Scan120 => 120.0,
    };
    let (w, h) = (sheet.w, sheet.h);
    let (page_w, page_h) = (w as f64 / sheet_dpi as f64, h as f64 / sheet_dpi as f64);
    let (ow, oh) = (
        (page_w * dpi).round() as usize,
        (page_h * dpi).round() as usize,
    );
    let s = rng.range(0.94, 1.0) * dpi / sheet_dpi as f64;
    let angle = rng.range(-1.6f64, 1.6).to_radians();
    let (sn, cs) = angle.sin_cos();
    let (tx, ty) = (
        rng.range(-0.01, 0.01) * ow as f64,
        rng.range(-0.01, 0.01) * oh as f64,
    );
    // Slant: how much the far side shrinks. Bend: a wave of up to 0.6 mm.
    let (kx, ky) = if phone {
        (rng.range(-0.04, 0.04), rng.range(-0.05, 0.05))
    } else {
        (0.0, 0.0)
    };
    let bend = if phone {
        rng.range(0.2, 0.6) * sheet_dpi as f64 / 25.4
    } else {
        0.0
    };
    let phase = rng.range(0.0, 6.0);
    let mut grey = vec![[0f32; 3]; ow * oh];
    for v in 0..oh {
        for u in 0..ow {
            let mut acc = [0u32; 3];
            for (i, j) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                let du = u as f64 + i - ow as f64 / 2.0 - tx;
                let dv = v as f64 + j - oh as f64 / 2.0 - ty;
                let d = 1.0 + kx * du / ow as f64 + ky * dv / oh as f64;
                let x = (cs * du + sn * dv) / d / s + w as f64 / 2.0;
                let mut y = (-sn * du + cs * dv) / d / s + h as f64 / 2.0;
                if bend != 0.0 {
                    y += bend
                        * (x / w as f64 * 3.5 + phase).sin()
                        * (y / h as f64 * std::f64::consts::PI).sin();
                }
                if x >= 0.0 && y >= 0.0 && (x as usize) < w && (y as usize) < h {
                    let p = (y as usize * w + x as usize) * 3;
                    for c in 0..3 {
                        acc[c] += sheet.px[p + c] as u32;
                    }
                } else {
                    for a in &mut acc {
                        *a += 255;
                    }
                }
            }
            // Toner gain: mid greys go darker.
            grey[v * ow + u] = acc.map(|a| {
                let a = a as f32 / 1020.0;
                a * a.sqrt().sqrt() * 255.0
            });
        }
    }
    let sigma: f32 = if phone { 0.9 } else { 0.7 };
    let kernel: [f32; 5] =
        std::array::from_fn(|i| (-((i as f32 - 2.0).powi(2)) / (2.0 * sigma * sigma)).exp());
    let sum: f32 = kernel.iter().sum();
    for (dx, dy) in [(1usize, 0usize), (0, 1)] {
        let src = grey.clone();
        for y in 2..oh - 2 {
            for x in 2..ow - 2 {
                for c in 0..3 {
                    let mut t = 0.0;
                    for (k, f) in kernel.iter().enumerate() {
                        t += src[(y + k * dy - 2 * dy) * ow + x + k * dx - 2 * dx][c] * f;
                    }
                    grey[y * ow + x][c] = t / sum;
                }
            }
        }
    }
    let shade = if phone {
        rng.range(0.2, 0.42)
    } else {
        rng.range(0.0, 0.06)
    };
    let noise = if phone { 4.0 } else { 2.5 };
    let flip = rng.f() < 0.5;
    let mut out = Vec::with_capacity(ow * oh * 3);
    for (i, p) in grey.iter().enumerate() {
        let across = (i % ow) as f64 / ow as f64;
        let across = if flip { 1.0 - across } else { across };
        let ramp = (across * 0.6 + (i / ow) as f64 / oh as f64 * 0.4).powi(2);
        let light = (0.96 * (1.0 - shade * ramp)) as f32;
        let n = (rng.normal() * noise) as f32;
        out.extend(p.map(|v| ((v * 0.9 + 14.0) * light + n).clamp(0.0, 255.0) as u8));
    }
    let mut picture = image::RgbImage::from_raw(ow as u32, oh as u32, out).expect("the size fits");
    picture = match turns % 4 {
        1 => image::imageops::rotate90(&picture),
        2 => image::imageops::rotate180(&picture),
        3 => image::imageops::rotate270(&picture),
        _ => picture,
    };
    let quality = if phone {
        60 + rng.below(20) as u8
    } else {
        75 + rng.below(15) as u8
    };
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, quality)
        .encode_image(&picture)
        .expect("written to memory");
    jpeg
}

/// Compares one captured page, taken as page `page` of the document.
pub fn compare(pdf: &[u8], scan: &[u8]) -> ScanPage {
    let options = tegas_paper::Options {
        limits: Limits::default(),
        page: None,
        only: None,
    };
    let mut report = tegas_paper::compare(pdf, scan, &options).expect("a readable scan");
    report.pages.remove(0)
}

/// Whether a region of one of `kinds` lies over the box, 1.5 mm to spare.
pub fn over(regions: &[Region], b: [f64; 4], kinds: &[Kind]) -> bool {
    regions.iter().any(|r| {
        kinds.contains(&r.kind)
            && (r.x as f64) < b[2] + 1.5
            && (r.x + r.width) as f64 > b[0] - 1.5
            && (r.y as f64) < b[3] + 1.5
            && (r.y + r.height) as f64 > b[1] - 1.5
    })
}

pub fn has(regions: &[Region], kind: Kind) -> bool {
    regions.iter().any(|r| r.kind == kind)
}

/// The baseline origin (mm from the top left) and the size in points of each
/// run of text on a page, as far as the content stream of the page says.
pub fn text_runs(pdf: &[u8], page: usize) -> Vec<(f64, f64, f64)> {
    use lopdf::{content::Content, Document, Object};
    type M = [f64; 6];
    const ONE: M = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    fn times(a: M, b: M) -> M {
        [
            a[0] * b[0] + a[1] * b[2],
            a[0] * b[1] + a[1] * b[3],
            a[2] * b[0] + a[3] * b[2],
            a[2] * b[1] + a[3] * b[3],
            a[4] * b[0] + a[5] * b[2] + b[4],
            a[4] * b[1] + a[5] * b[3] + b[5],
        ]
    }
    let number = |o: &Object| o.as_float().map(|v| v as f64).unwrap_or(0.0);
    let doc = Document::load_mem(pdf).expect("a PDF");
    let id = doc.get_pages().into_values().nth(page).expect("the page");
    let mut at = id;
    let height = loop {
        let dict = doc.get_dictionary(at).expect("a page");
        if let Ok(b) = dict.get(b"MediaBox").and_then(Object::as_array) {
            break number(&b[3]);
        }
        at = dict
            .get(b"Parent")
            .and_then(Object::as_reference)
            .expect("a parent");
    };
    let data = doc.get_page_content(id);
    let content = Content::decode(&data).expect("readable content");
    let (mut ctm, mut tm, mut size) = (ONE, ONE, 0.0);
    let mut saved = Vec::new();
    let mut out = Vec::new();
    for op in content.operations {
        let v: Vec<f64> = op.operands.iter().map(number).collect();
        match op.operator.as_str() {
            "q" => saved.push(ctm),
            "Q" => ctm = saved.pop().unwrap_or(ONE),
            "cm" if v.len() == 6 => ctm = times([v[0], v[1], v[2], v[3], v[4], v[5]], ctm),
            "BT" => tm = ONE,
            "Tm" if v.len() == 6 => tm = [v[0], v[1], v[2], v[3], v[4], v[5]],
            "Td" | "TD" if v.len() == 2 => tm = times([1.0, 0.0, 0.0, 1.0, v[0], v[1]], tm),
            "Tf" if v.len() == 2 => size = v[1],
            "Tj" | "TJ" => {
                let m = times(tm, ctm);
                let k = 25.4 / 72.0;
                out.push((m[4] * k, (height - m[5]) * k, size * m[2].hypot(m[3])));
            }
            _ => {}
        }
    }
    out
}

/// The size in points of the text that a box of a change lies in.
pub fn size_at(runs: &[(f64, f64, f64)], b: [f64; 4]) -> f64 {
    let on_line = |r: &&(f64, f64, f64)| r.1 > b[1] - 1.0 && r.1 < b[3] + 2.5;
    runs.iter()
        .filter(on_line)
        .filter(|r| r.0 < b[0] + 1.0)
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .or_else(|| runs.iter().find(on_line))
        .map_or(10.0, |r| r.2)
}

/// Like [`changed`], one box for each line or block of lines that changed.
pub fn changed_bands(a: &Sheet, b: &Sheet, dpi: u32) -> Vec<[f64; 4]> {
    let mut out: Vec<[f64; 4]> = Vec::new();
    if (a.w, a.h) != (b.w, b.h) {
        return out;
    }
    let k = dpi as f64 / 25.4;
    for y in 0..a.h {
        for x in 0..a.w {
            if a.px[(y * a.w + x) * 3].abs_diff(b.px[(y * a.w + x) * 3]) > 90 {
                let (x, y) = (x as f64 / k, y as f64 / k);
                match out.last_mut() {
                    Some(o) if y - o[3] < 2.0 => {
                        *o = [o[0].min(x), o[1], o[2].max(x), y];
                    }
                    _ => out.push([x, y, x, y]),
                }
            }
        }
    }
    out
}

/// Every body line that can be taken out: a list item, a table row or a line of
/// a paragraph.
pub fn removable_lines(source: &str, rng: &mut Rng) -> Vec<Change> {
    let body = source.find("\n---\n").map_or(0, |i| i + 5);
    let lines: Vec<&str> = source[body..].split_inclusive('\n').collect();
    let mut out = Vec::new();
    let mut at = body;
    for (i, line) in lines.iter().enumerate() {
        let t = line.trim_start();
        let rule = |s: &str| s.trim_start().starts_with("|-") || s.trim_start().starts_with("| -");
        let header = lines.get(i + 1).is_some_and(|n| rule(n));
        if t.len() > 12 && !t.starts_with(['#', ':', '!', '`', '{', '$']) && !rule(t) && !header {
            out.push((at, line.len(), String::new()));
        }
        at += line.len();
    }
    shuffle(&mut out, rng);
    out
}

/// Pairs of names (two to four capitalised words) on different lines of the
/// body, each as the two changes that swap them.
pub fn name_swaps(source: &str, rng: &mut Rng) -> Vec<[Change; 2]> {
    let body = source.find("\n---\n").map_or(0, |i| i + 5);
    let mut names: Vec<(usize, usize, usize)> = Vec::new();
    let mut at = body;
    for (number, line) in source[body..].split_inclusive('\n').enumerate() {
        let start = at;
        at += line.len();
        if line
            .trim_start()
            .starts_with(['#', ':', '!', '`', '{', '$'])
        {
            continue;
        }
        // Runs of capitalised words with single spaces between them.
        let mut run: Vec<(usize, usize)> = Vec::new();
        let mut i = 0;
        for word in line.split_inclusive(|c: char| !c.is_alphabetic()) {
            let n = word.trim_end_matches(|c: char| !c.is_alphabetic()).len();
            let capital = word.chars().next().is_some_and(char::is_uppercase);
            if capital {
                run.push((i, i + n));
            }
            if !capital || word[n..] != *" " {
                if (2..=4).contains(&run.len()) {
                    let (a, b) = (run[0].0, run[run.len() - 1].1);
                    if !line[..a].ends_with('{') {
                        names.push((number, start + a, b - a));
                    }
                }
                run.clear();
            }
            i += word.len();
        }
    }
    let text = |n: &(usize, usize, usize)| source[n.1..n.1 + n.2].to_string();
    let mut out = Vec::new();
    for (i, a) in names.iter().enumerate() {
        for b in &names[i + 1..] {
            if a.0 != b.0 && text(a) != text(b) {
                out.push([(a.1, a.2, text(b)), (b.1, b.2, text(a))]);
            }
        }
    }
    shuffle(&mut out, rng);
    out
}

fn shuffle<T>(v: &mut [T], rng: &mut Rng) {
    for i in (1..v.len()).rev() {
        v.swap(i, rng.below(i + 1));
    }
}

/// Adds a short piece of the page's own print in a side margin, as added text.
/// Gives its box in mm.
pub fn margin_text(sheet: &mut Sheet, dpi: u32, rng: &mut Rng) -> Option<[f64; 4]> {
    const W: f64 = 13.0;
    const H: f64 = 4.2;
    let k = dpi as f64 / 25.4;
    let px = |mm: f64| (mm * k) as usize;
    let (page_w, page_h) = (sheet.w as f64 / k, sheet.h as f64 / k);
    let dark = |s: &Sheet, x0: f64, y0: f64, w: f64, h: f64| {
        let mut n = 0;
        for y in (px(y0)..px(y0 + h).min(s.h)).step_by(3) {
            for x in (px(x0)..px(x0 + w).min(s.w)).step_by(3) {
                n += (s.px[(y * s.w + x) * 3] < 128) as usize;
            }
        }
        n
    };
    let area = (px(W) / 3) * (px(H) / 3);
    // A piece with text in it, not a filled bar.
    let (sx, sy) = (0..4000).find_map(|_| {
        let x = rng.range(25.0, page_w - 45.0);
        let y = rng.range(25.0, page_h - 50.0);
        let n = dark(sheet, x, y, W, H);
        (n * 100 > area * 8
            && n * 100 < area * 30
            && dark(sheet, x, y, W, 0.3) == 0
            && dark(sheet, x, y + H - 0.3, W, 0.3) == 0)
            .then_some((x, y))
    })?;
    let (dx, dy) = (0..4000).find_map(|_| {
        let x = if rng.f() < 0.5 { 5.0 } else { page_w - 5.0 - W };
        let y = rng.range(25.0, page_h - 50.0);
        (dark(sheet, x - 1.0, y - 1.0, W + 2.0, H + 2.0) == 0).then_some((x, y))
    })?;
    for j in 0..px(H) {
        for i in 0..px(W) {
            let from = ((px(sy) + j) * sheet.w + px(sx) + i) * 3;
            let to = ((px(dy) + j) * sheet.w + px(dx) + i) * 3;
            for c in 0..3 {
                sheet.px[to + c] = sheet.px[to + c].min(sheet.px[from + c]);
            }
        }
    }
    Some([dx, dy, dx + W, dy + H])
}

/// Fills every dark pixel of a copy of some print with `grey` on blank paper,
/// as added text in a light ink. Gives its box in mm.
pub fn grey_text(sheet: &mut Sheet, dpi: u32, grey: u8, rng: &mut Rng) -> Option<[f64; 4]> {
    let from = sheet.clone();
    let place = margin_text(sheet, dpi, rng)?;
    let k = dpi as f64 / 25.4;
    for y in (place[1] * k) as usize..((place[3] * k) as usize).min(sheet.h) {
        for x in (place[0] * k) as usize..((place[2] * k) as usize).min(sheet.w) {
            let at = (y * sheet.w + x) * 3;
            if sheet.px[at..at + 3] != from.px[at..at + 3] {
                let ink = 255 - sheet.px[at] as u32;
                let v = (255 - ink * (255 - grey as u32) / 255) as u8;
                sheet.px[at..at + 3].fill(v);
            }
        }
    }
    Some(place)
}

/// Fills a box of the sheet, in mm, with one grey.
pub fn fill(sheet: &mut Sheet, dpi: u32, b: [f64; 4], grey: u8) {
    let k = dpi as f64 / 25.4;
    for y in (b[1] * k) as usize..((b[3] * k) as usize).min(sheet.h) {
        let (x0, x1) = ((b[0] * k) as usize, ((b[2] * k) as usize).min(sheet.w));
        sheet.px[(y * sheet.w + x0) * 3..(y * sheet.w + x1) * 3].fill(grey);
    }
}

/// Writes white text, a piece of the page's own print the other way round,
/// into the plain part of a filled area. Gives its box in mm, or `None` when
/// the page has no such area.
pub fn white_on_dark(sheet: &mut Sheet, dpi: u32, rng: &mut Rng) -> Option<[f64; 4]> {
    const W: f64 = 13.0;
    const H: f64 = 4.2;
    let k = dpi as f64 / 25.4;
    let px = |mm: f64| (mm * k) as usize;
    let (page_w, page_h) = (sheet.w as f64 / k, sheet.h as f64 / k);
    let at = |s: &Sheet, x: usize, y: usize| s.px[(y * s.w + x) * 3..][..3].to_vec();
    let plain = |s: &Sheet, x0: f64, y0: f64| {
        let first = at(s, px(x0), px(y0));
        let grey = (first[0] as u32 * 3 + first[1] as u32 * 6 + first[2] as u32) / 10;
        grey < 150
            && (px(y0)..px(y0 + H)).step_by(4).all(|y| {
                (px(x0)..px(x0 + W))
                    .step_by(4)
                    .all(|x| at(s, x, y) == first)
            })
    };
    let (dx, dy) = (0..40_000).find_map(|_| {
        let x = rng.range(8.0, page_w - 8.0 - W);
        let y = rng.range(8.0, page_h - 8.0 - H);
        (plain(sheet, x - 1.0, y - 1.0) && plain(sheet, x + 1.0, y + 1.0) && plain(sheet, x, y))
            .then_some((x, y))
    })?;
    // Text from somewhere on the page: its dark pixels become white.
    let mut source = sheet.clone();
    let place = margin_text(&mut source, dpi, rng)?;
    let (mw, mh) = (px(place[2] - place[0]), px(place[3] - place[1]));
    for y in 0..mh.min(px(H)) {
        for x in 0..mw.min(px(W)) {
            let (sx, sy) = (px(place[0]) + x, px(place[1]) + y);
            let v = source.px[(sy * sheet.w + sx) * 3];
            if v < 128 {
                let to = ((px(dy) + y) * sheet.w + px(dx) + x) * 3;
                sheet.px[to..to + 3].fill(255);
            }
        }
    }
    Some([dx, dy, dx + W, dy + H])
}

/// A thin pen line down the left margin and along the bottom one. Its box spans
/// most of the page; its ink is nowhere near the text.
pub fn margin_stroke(sheet: &mut Sheet, dpi: u32) {
    let k = dpi as f64 / 25.4;
    let (w, h) = (sheet.w as f64 / k, sheet.h as f64 / k);
    fill(sheet, dpi, [9.0, 30.0, 9.5, h - 9.0], 40);
    fill(sheet, dpi, [9.0, h - 9.5, w - 60.0, h - 9.0], 40);
}

/// Cuts `mm` off the left side of a JPEG scan of an upright A4 sheet, as a
/// picture that does not show all of it.
pub fn crop_left(scan: &[u8], mm: f64) -> Vec<u8> {
    let picture = image::load_from_memory(scan).expect("a JPEG").to_rgb8();
    let cut = (mm / 210.0 * picture.width() as f64) as u32;
    let part = image::imageops::crop_imm(&picture, cut, 0, picture.width() - cut, picture.height());
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 85)
        .encode_image(&part.to_image())
        .expect("written to memory");
    out
}

/// A PDF of the objects, numbered from 1; the first is the catalog.
pub fn pdf_of(objects: &[Vec<u8>]) -> Vec<u8> {
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut at = Vec::new();
    for (i, body) in objects.iter().enumerate() {
        at.push(out.len());
        out.extend(format!("{} 0 obj\n", i + 1).bytes());
        out.extend(body);
        out.extend(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).bytes());
    for a in at {
        out.extend(format!("{a:010} 00000 n \n").bytes());
    }
    let size = objects.len() + 1;
    out.extend(
        format!("trailer\n<< /Root 1 0 R /Size {size} >>\nstartxref\n{xref}\n%%EOF\n").bytes(),
    );
    out
}

/// A stream object.
pub fn stream(dict: &str, data: &[u8]) -> Vec<u8> {
    let mut out = format!("<< {dict} /Length {} >>\nstream\n", data.len()).into_bytes();
    out.extend(data);
    out.extend(b"\nendstream");
    out
}

/// One JPEG on a page of `width` points, as a scanner stores it; `content` is
/// drawn after it, and `page` is added to the page dictionary.
pub fn scan_pdf(jpeg: &[u8], width: f64, content: &str, page: &str) -> Vec<u8> {
    let (w, h) = image::load_from_memory(jpeg)
        .expect("a JPEG")
        .to_rgb8()
        .dimensions();
    let height = width * h as f64 / w as f64;
    let draw = format!("q {width} 0 0 {height} 0 0 cm /P Do Q\n{content}");
    let picture = format!(
        "/Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceRGB \
         /BitsPerComponent 8 /Filter /DCTDecode"
    );
    pdf_of(&[
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width} {height}] /Contents 4 0 R \
             /Resources << /XObject << /P 5 0 R >> /Font << /F 6 0 R >> >> {page} >>"
        )
        .into_bytes(),
        stream("", draw.as_bytes()),
        stream(&picture, jpeg),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec(),
    ])
}

/// Draws a QR code with `text` at a place in mm, in modules of 0.6 mm, on white.
pub fn qr(sheet: &mut Sheet, dpi: u32, x: f64, y: f64, text: &str) {
    let code =
        qrcodegen::QrCode::encode_text(text, qrcodegen::QrCodeEcc::Quartile).expect("a short text");
    let (size, m) = (code.size(), 0.6);
    fill(
        sheet,
        dpi,
        [
            x - 2.4,
            y - 2.4,
            x + size as f64 * m + 2.4,
            y + size as f64 * m + 2.4,
        ],
        255,
    );
    for j in 0..size {
        for i in 0..size {
            if code.get_module(i, j) {
                let (a, b) = (x + i as f64 * m, y + j as f64 * m);
                fill(sheet, dpi, [a, b, a + m, b + m], 0);
            }
        }
    }
}

/// A page full of the finder squares of QR codes.
pub fn squares(sheet: &mut Sheet, dpi: u32) {
    let (w, h) = (
        sheet.w as f64 * 25.4 / dpi as f64,
        sheet.h as f64 * 25.4 / dpi as f64,
    );
    fill(sheet, dpi, [0.0, 0.0, w, h], 255);
    let mut y = 5.0;
    while y + 9.0 < h {
        let mut x = 5.0;
        while x + 9.0 < w {
            for (from, to, grey) in [(0.0, 7.0, 0), (1.0, 6.0, 255), (2.0, 5.0, 0)] {
                fill(sheet, dpi, [x + from, y + from, x + to, y + to], grey);
            }
            x += 9.0;
        }
        y += 9.0;
    }
}

/// Makes what `sheet` has that `before` had not as pale as `grey`.
pub fn fade(sheet: &mut Sheet, before: &Sheet, grey: u8) {
    let pairs = sheet.px.as_chunks_mut::<3>().0.iter_mut();
    for (p, o) in pairs.zip(before.px.as_chunks::<3>().0) {
        if p != o {
            p.fill(grey);
        }
    }
}

/// The box of the changed letters themselves, not of the text that a change
/// pushed along, and whether nothing after them moved. `band` is the box of all
/// differing pixels of one line; `a` is the original print and `b` the changed.
pub fn letters(a: &Sheet, b: &Sheet, dpi: u32, band: [f64; 4]) -> ([f64; 4], bool) {
    let k = dpi as f64 / 25.4;
    let dark = |s: &Sheet, x: usize, y: usize| s.px[(y * s.w + x) * 3] < 128;
    let inked = |y: usize| (0..a.w).any(|x| dark(a, x, y) != dark(b, x, y));
    // The rows of the line: out from what differs while a column near it has
    // ink, at most 3 mm.
    let (x0, x1) = (
        ((band[0] - 1.0).max(0.0) * k) as usize,
        ((band[2] + 1.0) * k) as usize,
    );
    let ink = |y: usize| (x0..x1.min(a.w)).any(|x| dark(a, x, y) || dark(b, x, y));
    let (mut top, mut low) = ((band[1] * k) as usize, (band[3] * k) as usize);
    while !inked(top) && top < low {
        top += 1;
    }
    let most = (3.0 * k) as usize;
    let (from, to) = (top.saturating_sub(most), (low + most).min(a.h - 1));
    while top > from && ink(top - 1) {
        top -= 1;
    }
    while low < to && ink(low + 1) {
        low += 1;
    }
    // Letters: runs of columns with ink.
    let blobs = |s: &Sheet| {
        let mut out: Vec<(usize, usize)> = Vec::new();
        for x in 0..s.w {
            if (top..=low).any(|y| dark(s, x, y)) {
                match out.last_mut() {
                    Some(o) if o.1 == x => o.1 = x + 1,
                    _ => out.push((x, x + 1)),
                }
            }
        }
        out
    };
    // The same letter: as wide, and no dark pixel of one further than a pixel
    // from the other, but for a few.
    let same = |p: (usize, usize), q: (usize, usize)| {
        if (p.1 - p.0).abs_diff(q.1 - q.0) > 2 {
            return false;
        }
        let alone = |s: &Sheet, p: (usize, usize), t: &Sheet, q: (usize, usize)| {
            let (mut n, mut all) = (0u32, 0u32);
            for y in top..=low {
                for x in p.0..p.1 {
                    if !dark(s, x, y) {
                        continue;
                    }
                    all += 1;
                    let u = q.0 + (x - p.0);
                    let near = (y.saturating_sub(1)..=y + 1)
                        .any(|v| (u.saturating_sub(1)..=u + 1).any(|u| dark(t, u.min(t.w - 1), v)));
                    n += !near as u32;
                }
            }
            (n, all)
        };
        let (n, all) = alone(a, p, b, q);
        let (m, other) = alone(b, q, a, p);
        (n + m) * 50 <= all + other
    };
    let (p, q) = (blobs(a), blobs(b));
    let head = p.iter().zip(&q).take_while(|(p, q)| same(**p, **q)).count();
    let tail = p[head..]
        .iter()
        .rev()
        .zip(q[head..].iter().rev())
        .take_while(|(p, q)| same(**p, **q))
        .count();
    let still = p[p.len() - tail..]
        .iter()
        .zip(&q[q.len() - tail..])
        .all(|(p, q)| p.0.abs_diff(q.0) <= 2);
    let changed: Vec<(usize, usize)> = p[head..p.len() - tail]
        .iter()
        .chain(&q[head..q.len() - tail])
        .copied()
        .collect();
    let (Some(left), Some(right)) = (
        changed.iter().map(|c| c.0).min(),
        changed.iter().map(|c| c.1).max(),
    ) else {
        return (band, false);
    };
    ([left as f64 / k, band[1], right as f64 / k, band[3]], still)
}
