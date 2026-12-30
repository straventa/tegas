//! One page: fit the scan over the original, take the ink of both, and give
//! what is only in one of them to [`crate::regions`].

use crate::fit::{self, Point, H};
use crate::image::{Gray, Rgb};
use crate::page::Found;
use crate::{glyph, local, regions, ScanPage, Status, MM};

/// The dpi floors: 150 and 250 as documented, less 2, as the fit of a scan at
/// just that resolution comes out a little under it.
const COARSEST: f64 = 148.0;
/// Two axes of a scan this near to each other are one resolution.
const ALIKE: f64 = 0.9;
const FULL: f64 = 248.0;
/// The outer millimetres of the sheet in which nothing is compared: a scanner
/// shows shadows and the edge of the paper there.
const EDGE: f64 = 4.0;
/// Print is compared tile by tile, and a tile that comes within 1 mm of the
/// uncompared edge is left out; so print is compared from this far in.
pub const PRINT_EDGE: f64 = 5.0;
/// A code read from the scan stands at the place of the original's code when
/// its corners are this near, in mm.
const IN_PLACE: f64 = 2.0;
/// The ink of the two pictures on the grid of the original.
pub struct Ink<'a> {
    pub reference: &'a Gray,
    /// The scan, evened out, on white.
    pub scan: Gray,
    pub chroma: Gray,
    /// Where the scan has no picture, or the page code stands.
    pub outside: Vec<bool>,
    pub masked: Vec<bool>,
}

pub fn compare(
    reference: &Gray,
    picture: &Rgb,
    corners: Option<([Point; 4], [Point; 4])>,
    code: Option<&Found>,
    checked: bool,
    result: &mut ScanPage,
) {
    let mut flat = picture.gray();
    // A first evening out for the fit; the cell is for about 200 to 300 dpi.
    let guess = corners.map_or(picture.w.min(picture.h) as f64 / 210.0, |(r, s)| {
        MM * (s[1].0 - s[0].0).hypot(s[1].1 - s[0].1) / (r[1].0 - r[0].0).hypot(r[1].1 - r[0].1)
    });
    flatten(&mut flat, (6.0 * guess).clamp(24.0, 400.0) as usize);
    let map = match corners {
        Some((original, found)) => fit::from_code(reference, &flat, original, found),
        None => fit::without_code(reference, &flat),
    };
    let Some(map) = map else {
        result.status = Status::NotMatched;
        return;
    };
    // The pixels of the scan in one of the original, across and down, through
    // the middle of the page.
    let along = |from: Point, to: Point| {
        let (a, b) = (
            fit::apply(&map, from.0, from.1),
            fit::apply(&map, to.0, to.1),
        );
        (b.0 - a.0).hypot(b.1 - a.1) / (to.0 - from.0).hypot(to.1 - from.1)
    };
    let (w, h) = (reference.w as f64, reference.h as f64);
    let across = along((0.0, h / 2.0), (w, h / 2.0));
    let down = along((w / 2.0, 0.0), (w / 2.0, h));
    // A picture with fewer dots one way than the other, such as a fax, counts
    // by the fewer. A small difference is the lean of a phone or the error of
    // the fit, and does not count.
    let scale = if down < across * ALIKE {
        down
    } else if across < down * ALIKE {
        across.min(down)
    } else {
        across
    };
    let dpi = 300.0 * scale * picture.shrunk as f64 * picture.fine;
    if !dpi.is_finite() || !(20.0..=5000.0).contains(&dpi) {
        result.status = Status::NotMatched;
        return;
    }
    result.dpi = Some(dpi as f32);
    result.status = match dpi {
        d if d < COARSEST => Status::TooCoarse,
        d if d < FULL => Status::ComparedCoarse,
        _ => Status::Compared,
    };
    if result.status == Status::TooCoarse {
        result.regions.push(crate::Region {
            kind: crate::Kind::Unclear,
            x: 0.0,
            y: 0.0,
            width: (reference.w as f64 / MM) as f32,
            height: (reference.h as f64 / MM) as f32,
        });
        result.marked = regions::mark(
            picture,
            &map,
            None,
            reference.w,
            reference.h,
            &result.regions,
        );
        return;
    }

    let (w, h) = (reference.w, reference.h);
    let mut first = Gray::new(w, h, 255);
    for y in 0..h {
        for x in 0..w {
            let p = fit::apply(&map, x as f64, y as f64);
            first.px[y * w + x] = flat.sample(p.0, p.1) as u8;
        }
    }
    let field = local::fit(reference, &first);
    // The code is left out only if the same payload was read from the scan,
    // there. Otherwise it is compared like any print.
    let code = code.filter(|(ours, _)| {
        let near = IN_PLACE * MM * dpi / 300.0 / picture.shrunk as f64 / picture.fine;
        checked
            && corners.is_some_and(|(_, theirs)| {
                ours.iter().zip(theirs).all(|(o, t)| {
                    let p = fit::apply(&map, o.0, o.1);
                    (p.0 - t.0).hypot(p.1 - t.1) <= near
                })
            })
    });
    let mut ink = lay(reference, picture, &flat, &map, &field, code);
    result.edge_mm = PRINT_EDGE as f32;
    let glyphs = glyph::compare(reference, &ink.scan, &ink.masked);
    glyphs.settle(&mut ink.scan);
    glyphs.settle(&mut ink.chroma);
    result.regions = regions::find(&ink, &glyphs);
    // Only a page that is Unclear as a whole, and fully sharp enough to judge.
    if glyphs.matched() < regions::MATCHED
        && result.status == Status::Compared
        && glyphs.mismatch(&ink.scan)
    {
        result.status = Status::DoesNotMatch;
    }
    result.marked = regions::mark(picture, &map, Some(&field), w, h, &result.regions);
}

/// Samples the scan once through both maps.
fn lay<'a>(
    reference: &'a Gray,
    picture: &Rgb,
    flat: &Gray,
    map: &H,
    field: &local::Field,
    code: Option<&Found>,
) -> Ink<'a> {
    let (w, h) = (reference.w, reference.h);
    let colour = picture.chroma();
    let mut scan = Gray::new(w, h, 255);
    let mut chroma = Gray::new(w, h, 0);
    let mut outside = vec![false; w * h];
    // What lies beside the picture is not paper that was seen.
    let all = [0.0, 0.0, flat.w as f64, flat.h as f64];
    let [left, top, right, bottom] = picture.cover.unwrap_or(all);
    let (lx, ly) = (left.max(0.0) + 8.0, top.max(0.0) + 8.0);
    let (mx, my) = (right.min(all[2]) - 9.0, bottom.min(all[3]) - 9.0);
    for y in 0..h {
        for x in 0..w {
            let (dx, dy) = field.at(x as f64, y as f64);
            let p = fit::apply(map, x as f64 + dx, y as f64 + dy);
            let i = y * w + x;
            if p.0 < lx || p.1 < ly || p.0 > mx || p.1 > my {
                outside[i] = true;
                continue;
            }
            scan.px[i] = flat.sample(p.0, p.1) as u8;
            chroma.px[i] = colour.sample(p.0, p.1) as u8;
        }
    }
    let mut masked = vec![false; w * h];
    // The edge of the sheet, and the code, whose text was compared. The quiet
    // zone round it is compared as the blank paper it is.
    let edge = (EDGE * MM) as usize;
    for y in 0..h {
        for x in 0..w {
            masked[y * w + x] = x < edge || y < edge || x + edge >= w || y + edge >= h;
        }
    }
    if let Some((corners, _)) = code {
        let pad = 0.5 * MM;
        let low = |f: fn(&Point) -> f64| corners.iter().map(f).fold(f64::MAX, f64::min) - pad;
        let high = |f: fn(&Point) -> f64| corners.iter().map(f).fold(0.0, f64::max) + pad;
        let (x0, x1) = (
            low(|p| p.0).max(0.0) as usize,
            (high(|p| p.0) as usize).min(w),
        );
        let (y0, y1) = (
            low(|p| p.1).max(0.0) as usize,
            (high(|p| p.1) as usize).min(h),
        );
        for y in y0..y1 {
            masked[y * w + x0..y * w + x1.max(x0)].fill(true);
        }
    }
    Ink {
        reference,
        scan,
        chroma,
        outside,
        masked,
    }
}

/// Divides shadow out: the paper brightness of each cell, smoothed, becomes
/// white. Done on the scan itself, so that white from beyond its edge cannot
/// raise the paper level.
fn flatten(g: &mut Gray, cell: usize) {
    let (cw, ch) = (g.w.div_ceil(cell), g.h.div_ceil(cell));
    let mut paper = vec![0f64; cw * ch];
    for cy in 0..ch {
        for cx in 0..cw {
            let mut hist = [0u32; 256];
            for y in cy * cell..((cy + 1) * cell).min(g.h) {
                for x in cx * cell..((cx + 1) * cell).min(g.w) {
                    hist[g.px[y * g.w + x] as usize] += 1;
                }
            }
            let total: u32 = hist.iter().sum();
            let mut seen = 0;
            paper[cy * cw + cx] = (0..256)
                .rev()
                .find(|&v| {
                    seen += hist[v];
                    seen * 10 >= total
                })
                .unwrap_or(255) as f64;
        }
    }
    // A cell much darker than the paper of the page is print, such as a filled
    // cover, not shadow. It takes the level of the cells around it.
    let mut levels = paper.clone();
    levels.sort_by(f64::total_cmp);
    let least = 0.55 * levels[levels.len() * 9 / 10];
    let mut unknown: Vec<bool> = paper.iter().map(|&v| v < least).collect();
    loop {
        let found: Vec<(usize, f64)> = (0..cw * ch)
            .filter(|&i| unknown[i])
            .filter_map(|i| {
                let (x, y) = (i % cw, i / cw);
                let near: Vec<f64> = (y.saturating_sub(1)..(y + 2).min(ch))
                    .flat_map(|j| (x.saturating_sub(1)..(x + 2).min(cw)).map(move |k| j * cw + k))
                    .filter(|&j| !unknown[j])
                    .map(|j| paper[j])
                    .collect();
                (!near.is_empty()).then(|| (i, near.iter().sum::<f64>() / near.len() as f64))
            })
            .collect();
        if found.is_empty() {
            break;
        }
        for (i, v) in found {
            paper[i] = v;
            unknown[i] = false;
        }
    }
    let around = |v: &[f64], i: usize| -> Vec<f64> {
        let (x, y) = (i % cw, i / cw);
        (y.saturating_sub(1)..(y + 2).min(ch))
            .flat_map(|j| (x.saturating_sub(1)..(x + 2).min(cw)).map(move |k| j * cw + k))
            .map(|j| v[j])
            .collect()
    };
    let most: Vec<f64> = (0..cw * ch)
        .map(|i| around(&paper, i).into_iter().fold(1.0, f64::max))
        .collect();
    let field = Gray {
        w: cw,
        h: ch,
        px: (0..cw * ch)
            .map(|i| {
                let a = around(&most, i);
                (a.iter().sum::<f64>() / a.len() as f64) as u8
            })
            .collect(),
    };
    for y in 0..g.h {
        for x in 0..g.w {
            let fx = ((x as f64 + 0.5) / cell as f64 - 0.5).clamp(0.0, (cw - 1) as f64);
            let fy = ((y as f64 + 0.5) / cell as f64 - 0.5).clamp(0.0, (ch - 1) as f64);
            let level = field.sample(fx, fy).max(1.0);
            let i = y * g.w + x;
            g.px[i] = (g.px[i] as f64 * 255.0 / level).min(255.0) as u8;
        }
    }
}
