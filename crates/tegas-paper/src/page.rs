//! The page code: finding the QR and reading what it says.

use std::panic::{catch_unwind, AssertUnwindSafe};

use crate::image::Gray;

/// The parts of `TEGAS1 2/5 <52 base32 characters>`. The caller compares the
/// hash with that of its document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Code {
    pub page: u32,
    pub pages: u32,
    pub hash: String,
    /// The whole payload as read.
    pub text: String,
}

impl Code {
    pub fn parse(text: &str) -> Option<Code> {
        let mut parts = text.split(' ');
        if parts.next() != Some("TEGAS1") {
            return None;
        }
        let (page, pages) = parts.next()?.split_once('/')?;
        let number = |s: &str| {
            let plain = !s.is_empty() && s.len() <= 3 && s.bytes().all(|b| b.is_ascii_digit());
            plain.then(|| s.parse::<u32>().ok()).flatten()
        };
        let (page, pages) = (number(page)?, number(pages)?);
        let hash = parts.next()?;
        let base32 = |b: u8| b.is_ascii_uppercase() || b.is_ascii_digit();
        if parts.next().is_some() || hash.len() != 52 || !hash.bytes().all(base32) {
            return None;
        }
        (page >= 1 && page <= pages).then(|| Code {
            page,
            pages,
            hash: hash.to_string(),
            text: text.to_string(),
        })
    }
}

/// The corners of a code (top left, top right, bottom right, bottom left, as
/// the code stands, so a turned page is found turned) and its text.
pub type Found = ([(f64, f64); 4], String);

/// More finder squares than this in one area, and rqrr is not asked: it copies
/// the whole area for every three of them that might belong together, so a page
/// full of them would hold it for hours. A code has three, and a page has few
/// that only look alike.
const SQUARES: usize = 18;
/// The pixels that rqrr may copy for one page, about: the area of each attempt,
/// times the pairs of finder squares in it. A few seconds at most.
const WORK: u64 = 2_000_000_000;

/// Every different QR text that starts with `TEGAS`, with where it was first
/// seen. A small code on a whole page is missed quite often, so it is tried
/// again on each edge and corner of the page, larger, blurred and at fixed
/// thresholds, until the budget is spent.
pub fn find_all(g: &Gray) -> Vec<Found> {
    let (w, h) = (g.w, g.h);
    // Left, top, width, height: the two bottom corners, where the renderer puts
    // the code, the other edges and corners, and the whole page.
    let areas = [
        (w * 2 / 3, h * 3 / 4, w / 3, h / 4),
        (0, h * 3 / 4, w / 3, h / 4),
        (w / 4, h * 3 / 4, w / 2, h / 4),
        (w / 4, 0, w / 2, h / 4),
        (0, h / 4, w / 4, h / 2),
        (w * 3 / 4, h / 4, w / 4, h / 2),
        (0, 0, w / 3, h / 4),
        (w * 2 / 3, 0, w / 3, h / 4),
        (0, 0, w, h),
    ];
    let mut out: Vec<Found> = Vec::new();
    let mut left = WORK;
    for way in 0..5u8 {
        // Once a code is read, only the corners are tried the other ways: a
        // second code put elsewhere must not hide the one at its place.
        let good = out.iter().any(|(_, t)| Code::parse(t).is_some());
        let tried = match way {
            0 => &areas[..],
            _ if good => &areas[..2],
            _ => &areas[..8],
        };
        for &area in tried {
            let k = if way == 1 && area.2 * area.3 < 4_000_000 {
                2
            } else {
                1
            };
            let found = catch_unwind(AssertUnwindSafe(|| read(g, area, way, k, &mut left)))
                .unwrap_or_default();
            for (corners, text) in found {
                if !out.iter().any(|(_, t)| *t == text) {
                    out.push((corners, text));
                }
            }
        }
    }
    out
}

fn read(
    g: &Gray,
    (x0, y0, cw, ch): (usize, usize, usize, usize),
    way: u8,
    k: usize,
    left: &mut u64,
) -> Vec<Found> {
    let at = |x: usize, y: usize| g.at(x as isize, y as isize);
    let pixel = |x: usize, y: usize| {
        let (x, y) = (x0 + x / k, y0 + y / k);
        match way {
            2 => {
                let sum: u32 = (0..9)
                    .map(|i| {
                        at((x + i % 3).saturating_sub(1), (y + i / 3).saturating_sub(1)) as u32
                    })
                    .sum();
                (sum / 9) as u8
            }
            3 => {
                if at(x, y) < 110 {
                    0
                } else {
                    255
                }
            }
            4 => {
                if at(x, y) < 160 {
                    0
                } else {
                    255
                }
            }
            _ => at(x, y),
        }
    };
    let squares = squares(cw * k, ch * k, pixel) as u64;
    let cost = (cw * k * ch * k) as u64 * (1 + squares * squares / 4);
    if squares > SQUARES as u64 || cost > *left {
        return Vec::new();
    }
    *left -= cost;
    let mut image = rqrr::PreparedImage::prepare_from_greyscale(cw * k, ch * k, pixel);
    let found = image.detect_grids().into_iter().filter_map(|grid| {
        let (_, text) = grid.decode().ok()?;
        if !text.starts_with("TEGAS") {
            return None;
        }
        let corners = grid.bounds.map(|p| {
            (
                p.x as f64 / k as f64 + x0 as f64,
                p.y as f64 / k as f64 + y0 as f64,
            )
        });
        Some((corners, text))
    });
    found.collect()
}

/// How many finder squares of a QR code a picture holds, counting up to one
/// more than [`SQUARES`]: runs of dark, light, dark, light, dark as 1:1:3:1:1
/// across and down.
fn squares(w: usize, h: usize, pixel: impl Fn(usize, usize) -> u8) -> usize {
    let px: Vec<u8> = (0..w * h).map(|i| pixel(i % w, i / w)).collect();
    // Dark is under the mean of its surroundings, as rqrr sees it.
    const CELL: usize = 64;
    let gw = w.div_ceil(CELL);
    let mut sum = vec![(0u64, 0u64); gw * h.div_ceil(CELL)];
    for (i, &v) in px.iter().enumerate() {
        let cell = &mut sum[i / w / CELL * gw + i % w / CELL];
        *cell = (cell.0 + v as u64, cell.1 + 1);
    }
    let dark = |x: usize, y: usize| {
        let (total, n) = sum[y / CELL * gw + x / CELL];
        (px[y * w + x] as u64 + 8) * n < total
    };
    let like = |runs: [usize; 5]| {
        let unit = runs.iter().sum::<usize>() as f64 / 7.0;
        unit >= 1.0
            && [1.0, 1.0, 3.0, 1.0, 1.0]
                .iter()
                .zip(runs)
                .all(|(want, n)| (n as f64 - want * unit).abs() <= want * unit * 0.6)
    };
    // The five runs down through a place, from the middle one outwards.
    let down = |x: usize, y: usize| {
        let mut runs = [0; 5];
        for (step, order) in [(-1isize, [2, 1, 0]), (1, [2, 3, 4])] {
            let mut at = y as isize + if step > 0 { 1 } else { 0 };
            for (n, run) in order.into_iter().enumerate() {
                while at >= 0 && (at as usize) < h && dark(x, at as usize) == (n != 1) {
                    runs[run] += 1;
                    at += step;
                }
            }
        }
        like(runs)
    };
    let mut found: Vec<(usize, usize, usize)> = Vec::new();
    for y in (0..h).step_by(2) {
        let mut runs = [0usize; 5];
        let mut colour = false;
        for x in 0..=w {
            let now = x < w && dark(x, y);
            if x < w && now == colour {
                runs[4] += 1;
                continue;
            }
            // A run ends here; five that end in a dark one may be a square.
            if colour && like(runs) {
                let size = runs.iter().sum::<usize>();
                let middle = x - runs[4] - runs[3] - runs[2] / 2 - 1;
                let known = found
                    .iter()
                    .any(|f| f.0.abs_diff(middle) <= f.2 && f.1.abs_diff(y) <= f.2);
                if !known && down(middle, y) {
                    found.push((middle, y, size));
                    if found.len() > SQUARES {
                        return found.len();
                    }
                }
            }
            runs = [runs[1], runs[2], runs[3], runs[4], 1];
            colour = now;
        }
    }
    found.len()
}
