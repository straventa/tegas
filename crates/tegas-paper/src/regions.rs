//! Sorting what differs into regions, and drawing them.

use crate::fit::{self, H};
use crate::glyph::{Glyphs, SHARP};
use crate::image::Rgb;
use crate::ink::Ink;
use crate::level;
use crate::local::Field;
use crate::{Kind, Region, MM};

/// Ink of the original and of the scan: darker than this.
const INK: u8 = 150;
/// Text is darker than this; the rules of a table often are not.
const TEXT: u8 = 110;
/// Print that counts as there, when looking for added ink.
const REFERENCE_NEAR: u8 = 215;
/// The window in which added ink is summed: 1.5 mm.
const WINDOW: usize = 18;
/// The least added ink in a window that is reported, in mm².
const THRESHOLD: f64 = 0.035;
/// Added ink higher or wider than this is more than a letter.
const TALL: f64 = 9.0;
const WIDE: f64 = 16.0;
/// The least faint or light ink in a window that is reported, in mm²: more than
/// for dark ink, as noise comes closer to it. Tuned on the tuning half.
const FAINT_AREA: f64 = 0.12;
/// A scan whose darkest ink is closer to the paper than this is faint.
const FAINT: u32 = 95;
/// Below this, there is no ink at all.
const BLANK: u32 = 35;
/// Under this share of well matching tiles, the page is not judged.
pub const MATCHED: f32 = 0.75;
/// Print is Covered only if added pen ink lies this near the differing place:
/// 1 mm, about what a stroke and its blur spread.
const UNDER: usize = 12;
/// A group of differing pixels no larger than a letter, 4 mm, goes as one with
/// the part of it that is most: the blur of a stroke reaches a little past 1 mm.
const LETTER: f64 = 4.0;
/// A part of the sheet outside the picture counts when it is wider than 2 mm:
/// half of that, on each side of a pixel.
const UNSEEN: usize = 12;
/// A pen group no wider or higher than this, a stamp or initials, has one
/// Covered box; a longer stroke has one for each place where it crosses print.
const ONE_BOX: f64 = 40.0;
/// The side of those places: 8 mm.
const PIECE: usize = 95;
/// The side of the cells that are judged unclear: 12 mm.
const CELL: usize = 142;
/// Added ink whose colour is this far from grey is pen or stamp, not toner: a
/// JPEG of black print stays well under it.
const COLOUR: u8 = 55;
/// A cell with less dark print than this, about a short word, is not judged.
const PRINTED: u32 = 80;
/// Print of a cell that may be outside the picture unnoticed: a speck.
const SPECK: u32 = 20;
/// Solid print this near the edge of the page is taken for a bar off it.
const BAR: f64 = 12.0;

/// A box in pixels of the original: left, top, right, bottom.
type Area = [usize; 4];

fn mask(px: &[u8], w: usize, h: usize, below: u8, grow: bool) -> Vec<bool> {
    let m: Vec<bool> = px.iter().map(|&v| v < below).collect();
    if !grow {
        return m;
    }
    let mut out = m.clone();
    for y in 1..h.saturating_sub(1) {
        for x in 1..w.saturating_sub(1) {
            if m[y * w + x] {
                for j in y - 1..=y + 1 {
                    out[j * w + x - 1..j * w + x + 2].fill(true);
                }
            }
        }
    }
    out
}

/// Sums of a mask, for any box in four reads.
pub(crate) struct Sums {
    w: usize,
    v: Vec<u32>,
}

impl Sums {
    pub fn new(m: &[bool], w: usize, h: usize) -> Sums {
        let mut v = vec![0u32; (w + 1) * (h + 1)];
        for y in 0..h {
            let mut row = 0;
            for x in 0..w {
                row += m[y * w + x] as u32;
                v[(y + 1) * (w + 1) + x + 1] = v[y * (w + 1) + x + 1] + row;
            }
        }
        Sums { w: w + 1, v }
    }

    pub fn of(&self, [x0, y0, x1, y1]: Area) -> u32 {
        let at = |x: usize, y: usize| self.v[y * self.w + x];
        at(x1, y1) + at(x0, y0) - at(x1, y0) - at(x0, y1)
    }
}

/// Cells of `step` pixels that hold a set pixel, joined with their neighbours.
fn groups(
    set: impl Fn(usize) -> bool,
    w: usize,
    h: usize,
    step: usize,
) -> Vec<Vec<(usize, usize)>> {
    let (gw, gh) = (w.div_ceil(step), h.div_ceil(step));
    let mut on = vec![false; gw * gh];
    for y in 0..h {
        for x in 0..w {
            if set(y * w + x) {
                on[y / step * gw + x / step] = true;
            }
        }
    }
    let mut out = Vec::new();
    for start in 0..gw * gh {
        if !on[start] {
            continue;
        }
        on[start] = false;
        let mut todo = vec![start];
        let mut cells = Vec::new();
        while let Some(i) = todo.pop() {
            let (cx, cy) = (i % gw, i / gw);
            cells.push((cx, cy));
            for j in cy.saturating_sub(1)..(cy + 2).min(gh) {
                for k in cx.saturating_sub(1)..(cx + 2).min(gw) {
                    if on[j * gw + k] {
                        on[j * gw + k] = false;
                        todo.push(j * gw + k);
                    }
                }
            }
        }
        out.push(cells);
    }
    out
}

/// The most added ink in any window over the group, in mm².
fn score(sums: &Sums, cells: &[(usize, usize)], step: usize, w: usize, h: usize) -> f64 {
    let half = WINDOW / 2;
    cells
        .iter()
        .map(|&(cx, cy)| {
            let (x, y) = (cx * step + step / 2, cy * step + step / 2);
            sums.of([
                x.saturating_sub(half),
                y.saturating_sub(half),
                (x + half).min(w),
                (y + half).min(h),
            ])
        })
        .max()
        .unwrap_or(0) as f64
        / (MM * MM)
}

fn bounds(cells: &[(usize, usize)], step: usize, w: usize, h: usize) -> Area {
    cells.iter().fold([w, h, 0, 0], |a, &(cx, cy)| {
        [
            a[0].min(cx * step),
            a[1].min(cy * step),
            a[2].max(((cx + 1) * step).min(w)),
            a[3].max(((cy + 1) * step).min(h)),
        ]
    })
}

fn region(kind: Kind, a: Area) -> Region {
    let mm = |v: usize| (v as f64 / MM) as f32;
    Region {
        kind,
        x: mm(a[0]),
        y: mm(a[1]),
        width: mm(a[2] - a[0]),
        height: mm(a[3] - a[1]),
    }
}

/// The cells whose print cannot be judged: faint, blurred or not in the scan.
fn unclear(ink: &Ink) -> (Vec<bool>, usize) {
    let (w, h) = (ink.reference.w, ink.reference.h);
    let gw = w.div_ceil(CELL);
    let gh = h.div_ceil(CELL);
    let mut out = vec![false; gw * gh];
    for cy in 0..gh {
        for cx in 0..gw {
            let (mut printed, mut lost, mut total) = (0, 0, 0u32);
            let mut dark = [0u32; 256];
            let mut steep = [0u32; 256];
            for y in cy * CELL..((cy + 1) * CELL).min(h) {
                for x in cx * CELL..((cx + 1) * CELL).min(w) {
                    let i = y * w + x;
                    if ink.masked[i] {
                        continue;
                    }
                    let print = ink.reference.px[i] < TEXT;
                    printed += print as u32;
                    if ink.outside[i] {
                        lost += print as u32;
                        continue;
                    }
                    let v = ink.scan.px[i];
                    total += 1;
                    dark[v as usize] += 1;
                    let next = ink.scan.at(x as isize + 2, y as isize).abs_diff(v);
                    let below = ink.scan.at(x as isize, y as isize + 2).abs_diff(v);
                    steep[next.max(below) as usize] += 1;
                }
            }
            if printed < PRINTED {
                continue;
            }
            // The value that a fifth of the print, or 1 pixel in 200, is beyond.
            let few = (printed / 5).min(total / 200) + 1;
            let beyond = |hist: &[u32; 256], values: &mut dyn Iterator<Item = usize>| {
                let mut seen = 0;
                for v in values {
                    seen += hist[v];
                    if seen >= few {
                        return v as u32;
                    }
                }
                0
            };
            let contrast = 255 - beyond(&dark, &mut (0..256)).min(255);
            let edge = beyond(&steep, &mut (0..256).rev());
            let faint = (BLANK..FAINT).contains(&contrast);
            // A cell filled with one colour has no edges to be sharp.
            let blurred =
                contrast >= FAINT && printed * 2 < total && (edge as f64) < SHARP * contrast as f64;
            out[cy * gw + cx] = lost > SPECK || faint || blurred;
        }
    }
    (out, gw)
}

/// The parts of the sheet that the picture does not show, beyond the edge that
/// is not compared anyway, printed or not.
fn unseen(ink: &Ink) -> Vec<Area> {
    let (w, h) = (ink.reference.w, ink.reference.h);
    let gone: Vec<bool> = (0..w * h)
        .map(|i| ink.outside[i] && !ink.masked[i])
        .collect();
    let sums = Sums::new(&gone, w, h);
    let wide = |i: usize| {
        let (x, y) = (i % w, i / w);
        gone[i]
            && x >= UNSEEN
            && y >= UNSEEN
            && x + UNSEEN < w
            && y + UNSEEN < h
            && sums.of([x - UNSEEN, y - UNSEEN, x + UNSEEN + 1, y + UNSEEN + 1]) as usize
                == (2 * UNSEEN + 1) * (2 * UNSEEN + 1)
    };
    groups(wide, w, h, CELL / 4)
        .into_iter()
        .map(|cells| bounds(&cells, CELL / 4, w, h))
        .collect()
}

/// Thick solid print within 12 mm of the edge of the page, such as a bar that
/// bleeds off it. There is little print to fit it by, so its edges may be off
/// by more than a pixel.
fn bleeding(reference: &[bool], w: usize, h: usize) -> Vec<bool> {
    const HALF: usize = 9;
    const REACH: usize = HALF + 4;
    let sums = Sums::new(reference, w, h);
    let edge = (BAR * MM) as usize;
    let around = |x: usize, y: usize, r: usize| {
        [
            x.saturating_sub(r),
            y.saturating_sub(r),
            (x + r + 1).min(w),
            (y + r + 1).min(h),
        ]
    };
    let full = |x: usize, y: usize| {
        let a = around(x, y, HALF);
        sums.of(a) as usize == (a[2] - a[0]) * (a[3] - a[1])
    };
    let near_edge = |x: usize, y: usize| x < edge || y < edge || x + edge >= w || y + edge >= h;
    let core: Vec<bool> = (0..w * h)
        .map(|i| near_edge(i % w, i / w) && full(i % w, i / w))
        .collect();
    let core = Sums::new(&core, w, h);
    (0..w * h)
        .map(|i| core.of(around(i % w, i / w, REACH)) > 0)
        .collect()
}

/// Boxes that touch or overlap, joined into one, until none do.
fn join(mut areas: Vec<Area>, w: usize, h: usize) -> Vec<Area> {
    // Cells of 0.5 mm; neighbouring cells count as touching.
    const STEP: usize = 6;
    let gw = w.div_ceil(STEP);
    loop {
        let mut on = vec![false; gw * h.div_ceil(STEP)];
        for a in &areas {
            for y in a[1] / STEP..a[3].div_ceil(STEP) {
                on[y * gw + a[0] / STEP..y * gw + a[2].div_ceil(STEP)].fill(true);
            }
        }
        let parts = groups(|i| on[i / w / STEP * gw + i % w / STEP], w, h, STEP);
        let mut part = vec![0; on.len()];
        for (n, cells) in parts.iter().enumerate() {
            for &(x, y) in cells {
                part[y * gw + x] = n;
            }
        }
        let mut joined = vec![[w, h, 0, 0]; parts.len()];
        for a in &areas {
            let j = &mut joined[part[a[1] / STEP * gw + a[0] / STEP]];
            *j = [
                j[0].min(a[0]),
                j[1].min(a[1]),
                j[2].max(a[2]),
                j[3].max(a[3]),
            ];
        }
        let done = joined.len() == areas.len();
        areas = joined;
        if done {
            return areas;
        }
    }
}

pub fn find(ink: &Ink, glyphs: &Glyphs) -> Vec<Region> {
    let (w, h) = (ink.reference.w, ink.reference.h);
    // A page that mostly does not match is not judged at all: what looks added
    // there may be its own print, out of place.
    if glyphs.matched() < MATCHED {
        return vec![region(Kind::Unclear, [0, 0, w, h])];
    }
    let reference = mask(&ink.reference.px, w, h, INK, false);
    let reference_near = mask(&ink.reference.px, w, h, REFERENCE_NEAR, true);
    let scan = mask(&ink.scan.px, w, h, INK, false);
    let (doubt, gw) = unclear(ink);
    let bar = bleeding(&reference, w, h);
    let sure = |i: usize| {
        !ink.masked[i] && !ink.outside[i] && !bar[i] && !doubt[i / w / CELL * gw + i % w / CELL]
    };
    let dark: Vec<bool> = (0..w * h)
        .map(|i| sure(i) && scan[i] && !reference_near[i])
        .collect();
    // Even places are far enough from any edge that a bar is judged too.
    let faint = level::odd(ink, |i| {
        !ink.masked[i] && !ink.outside[i] && !doubt[i / w / CELL * gw + i % w / CELL]
    });
    let added: Vec<bool> = dark.iter().zip(&faint).map(|(&a, &b)| a || b).collect();
    let (mut different, mut marks, mut covered) = (Vec::new(), Vec::new(), Vec::new());
    // Stamps and pen: added ink that is large or coloured. The ink itself is
    // kept, not its box: a long stroke has a box over much of the page.
    let mut pens = vec![false; w * h];
    // Boxes of Covered that are not joined, as that would give one box again.
    let mut apart = Vec::new();

    // Cells of 0.5 mm join the strokes of a pen or a stamp.
    let sums = Sums::new(&dark, w, h);
    let pale = Sums::new(&faint, w, h);
    let print = Sums::new(&reference, w, h);
    for cells in groups(|i| added[i], w, h, 6) {
        if score(&sums, &cells, 6, w, h) < THRESHOLD && score(&pale, &cells, 6, w, h) < FAINT_AREA {
            continue;
        }
        let area = bounds(&cells, 6, w, h);
        let (mut n, mut coloured, mut touches) = (0u32, 0u32, false);
        for &(cx, cy) in &cells {
            for y in cy * 6..((cy + 1) * 6).min(h) {
                for x in cx * 6..((cx + 1) * 6).min(w) {
                    if !added[y * w + x] {
                        continue;
                    }
                    n += 1;
                    coloured += (ink.chroma.px[y * w + x] > COLOUR) as u32;
                    // Light ink on an even place is clear of any edge, so
                    // the comparison of the print does not see it.
                    touches |= !faint[y * w + x]
                        && print.of([
                            x.saturating_sub(4),
                            y.saturating_sub(4),
                            (x + 5).min(w),
                            (y + 5).min(h),
                        ]) > 0;
                }
            }
        }
        let large =
            (area[3] - area[1]) as f64 > TALL * MM || (area[2] - area[0]) as f64 > WIDE * MM;
        // Coloured when most of it is.
        let pen = large || coloured * 2 > n;
        // The pixels of the group, and those of them that lie on print.
        let mut on_print = Vec::new();
        if pen {
            for &(cx, cy) in &cells {
                let mut touching = false;
                for y in cy * 6..((cy + 1) * 6).min(h) {
                    for x in cx * 6..((cx + 1) * 6).min(w) {
                        if added[y * w + x] {
                            pens[y * w + x] = true;
                            touching |= print.of([
                                x.saturating_sub(4),
                                y.saturating_sub(4),
                                (x + 5).min(w),
                                (y + 5).min(h),
                            ]) > 0;
                        }
                    }
                }
                if touching {
                    on_print.push((cx, cy));
                }
            }
        }
        // Small ink on print is for the comparison of the print to judge.
        if !touches {
            marks.push(area);
        } else if pen {
            marks.push(area);
            if (area[2] - area[0]).max(area[3] - area[1]) as f64 <= ONE_BOX * MM {
                covered.push(area);
            } else {
                on_print.sort_by_key(|&(x, y)| (y * 6 / PIECE, x * 6 / PIECE));
                apart.extend(
                    on_print
                        .chunk_by(|a, b| {
                            (a.0 * 6 / PIECE, a.1 * 6 / PIECE) == (b.0 * 6 / PIECE, b.1 * 6 / PIECE)
                        })
                        .map(|piece| bounds(piece, 6, w, h)),
                );
            }
        }
    }

    let bad: Vec<bool> = (0..w * h).map(|i| sure(i) && glyphs.differs(i)).collect();
    // A difference is Covered only where pen ink lies on or near the pixels
    // that differ; the rest of the same group stays Different.
    let pens = Sums::new(&pens, w, h);
    let under: Vec<bool> = (0..w * h)
        .map(|i| {
            let (x, y) = (i % w, i / w);
            bad[i]
                && pens.of([
                    x.saturating_sub(UNDER),
                    y.saturating_sub(UNDER),
                    (x + UNDER + 1).min(w),
                    (y + UNDER + 1).min(h),
                ]) > 0
        })
        .collect();
    let (near, all) = (Sums::new(&under, w, h), Sums::new(&bad, w, h));
    let mut split = vec![false; w * h];
    for cells in groups(|i| bad[i], w, h, 6) {
        let area = bounds(&cells, 6, w, h);
        let small = (area[2] - area[0]).max(area[3] - area[1]) as f64 <= LETTER * MM;
        if small && near.of(area) * 2 >= all.of(area) {
            covered.push(area);
        } else if small || near.of(area) == 0 {
            different.push(area);
        } else {
            for &(cx, cy) in &cells {
                for y in cy * 6..((cy + 1) * 6).min(h) {
                    split[y * w + cx * 6..y * w + ((cx + 1) * 6).min(w)].fill(true);
                }
            }
        }
    }
    for cells in groups(|i| split[i] && under[i], w, h, 6) {
        covered.push(bounds(&cells, 6, w, h));
    }
    for cells in groups(|i| split[i] && bad[i] && !under[i], w, h, 6) {
        different.push(bounds(&cells, 6, w, h));
    }

    let mut out = Vec::new();
    for (kind, areas) in [
        (Kind::Different, different),
        (Kind::Added, marks),
        (Kind::Covered, covered),
    ] {
        out.extend(join(areas, w, h).into_iter().map(|a| region(kind, a)));
    }
    out.extend(apart.into_iter().map(|a| region(Kind::Covered, a)));
    let mut unclear: Vec<Area> = groups(|i| doubt[i / w / CELL * gw + i % w / CELL], w, h, CELL)
        .into_iter()
        .map(|cells| bounds(&cells, CELL, w, h))
        .collect();
    unclear.extend(unseen(ink));
    out.extend(
        join(unclear, w, h)
            .into_iter()
            .map(|a| region(Kind::Unclear, a)),
    );
    out
}

/// The scan laid on the page at 150 dpi, with a frame round each region: red
/// for different, blue for added, orange for covered, purple for unclear.
pub fn mark(
    picture: &Rgb,
    map: &H,
    field: Option<&Field>,
    w: usize,
    h: usize,
    regions: &[Region],
) -> Option<Vec<u8>> {
    let (mw, mh) = (w / 2, h / 2);
    let mut px = vec![0u8; mw * mh * 3];
    for y in 0..mh {
        for x in 0..mw {
            let (u, v) = (x as f64 * 2.0 + 0.5, y as f64 * 2.0 + 0.5);
            let (dx, dy) = field.map_or((0.0, 0.0), |f| f.at(u, v));
            let p = fit::apply(map, u + dx, v + dy);
            px[(y * mw + x) * 3..][..3].copy_from_slice(&picture.sample(p.0, p.1));
        }
    }
    for r in regions {
        let colour = match r.kind {
            Kind::Different => [220, 20, 30],
            Kind::Added => [20, 90, 220],
            Kind::Covered => [235, 140, 0],
            Kind::Unclear => [140, 60, 180],
        };
        // A little outside the region, and Covered outside Added.
        let pad = if r.kind == Kind::Covered { 7 } else { 3 };
        let at = |v: f32| (v as f64 * MM / 2.0) as usize;
        let (x0, y0) = (at(r.x).saturating_sub(pad), at(r.y).saturating_sub(pad));
        let (x1, y1) = (
            (at(r.x + r.width) + pad).min(mw),
            (at(r.y + r.height) + pad).min(mh),
        );
        for y in y0..y1 {
            for x in x0..x1 {
                if x < x0 + 3 || x + 3 >= x1 || y < y0 + 3 || y + 3 >= y1 {
                    px[(y * mw + x) * 3..][..3].copy_from_slice(&colour);
                }
            }
        }
    }
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, mw as u32, mh as u32);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header().ok()?;
    writer.write_image_data(&px).ok()?;
    writer.finish().ok()?;
    Some(out)
}
