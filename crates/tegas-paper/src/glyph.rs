//! The print itself, tile by tile: the original, blurred like the scan, is
//! fitted to each tile of the scan, and what is left over is what differs.

use crate::fit;
use crate::image::{blur, Gray};

/// The side of a tile, and of the window it is fitted in.
const TILE: usize = 20;
const WIN: usize = 56;
const LEFT: usize = (WIN - TILE) / 2;
/// Tiles this close to the edge of the page are left out: their windows, moved,
/// would leave the picture.
const PAD: usize = LEFT + 14;
/// How far a tile is searched, and how far it is followed at most.
const REACH: i32 = 8;
const SHIFT: f32 = 9.0;
/// How far a tile may stand from the median of its neighbours.
const MOST: f32 = 3.0;
/// The mean of 3 by 3 pixels of what is left over, in parts of the local
/// contrast, above which the print differs.
const LIMIT: f32 = 0.40;
/// A tile whose correlation is above this matches.
const GOOD: f32 = 0.8;
/// A tile above this is sure enough of its shift to steer its neighbours.
const SURE: f32 = 0.85;
/// A whole shift is searched only for a tile that does not fit this well where
/// it is, and is taken only if it gains this much: a shift must pay for itself,
/// or a changed letter is moved onto one like it.
const FITS: f32 = 0.93;
const GAIN: f32 = 0.03;
/// Print on a scan is darker than print drawn: its weight is this power.
const TONER: f32 = 1.15;
/// The print does not match, and is not merely unreadable, when the page can be
/// cut across so that above the cut almost every tile fits, as print that has
/// not moved does on a picture that is laid right, and under it few do; each
/// part holds this share of the tiles at least; and this share of the tiles that
/// fail is dark and sharp. Tuned on the tuning half, where a picture that could
/// not be fitted never fits so well above any cut.
const PART: f32 = 0.1;
const ABOVE: f32 = 0.98;
const UNDER: f32 = 0.4;
const READABLE: f32 = 0.6;
/// A tile with ink: this far between its lightest and darkest pixel.
const INKED: u8 = 95;
/// The steepest edge of sharp print, as a part of its contrast.
pub const SHARP: f64 = 0.22;

struct Tile {
    x: usize,
    y: usize,
    dx: f32,
    dy: f32,
    /// The correlation that the fit reached.
    fit: f32,
}

pub struct Glyphs {
    w: usize,
    tiles: Vec<Tile>,
    /// The 3 by 3 mean of what is left over.
    left: Vec<f32>,
}

impl Glyphs {
    pub fn differs(&self, i: usize) -> bool {
        self.left[i].abs() > LIMIT
    }

    /// The share of the tiles that match well.
    pub fn matched(&self) -> f32 {
        let good = self.tiles.iter().filter(|t| t.fit > GOOD).count();
        if self.tiles.is_empty() {
            1.0
        } else {
            good as f32 / self.tiles.len() as f32
        }
    }

    /// Whether the print fits from the top down to some line, and not below.
    fn breaks_off(&self) -> bool {
        // The tiles are in rows from the top down.
        let all = self.tiles.len();
        let good = self.tiles.iter().filter(|t| t.fit > GOOD).count();
        let part = (PART * all as f32) as usize;
        let mut above = 0;
        self.tiles.windows(2).enumerate().any(|(i, pair)| {
            above += (pair[0].fit > GOOD) as usize;
            let (cut, under) = (i + 1, all - i - 1);
            pair[0].y != pair[1].y
                && cut >= part
                && under >= part
                && above as f32 >= ABOVE * cut as f32
                && (good - above) as f32 <= UNDER * under as f32
        })
    }

    /// Whether the print can be read and is not the original's, as after a
    /// removed line.
    pub fn mismatch(&self, scan: &Gray) -> bool {
        let failing: Vec<&Tile> = self.tiles.iter().filter(|t| t.fit <= GOOD).collect();
        let sharp = |t: &&&Tile| {
            let (mut low, mut high, mut step) = (255u8, 0u8, 0u8);
            // In its window: a tile alone often falls between two lines.
            let (x0, y0) = (t.x * TILE - LEFT, t.y * TILE - LEFT);
            for y in y0..y0 + WIN {
                for x in x0..x0 + WIN {
                    let v = scan.px[y * self.w + x];
                    (low, high) = (low.min(v), high.max(v));
                    step = step.max(v.abs_diff(scan.at(x as isize + 2, y as isize)));
                    step = step.max(v.abs_diff(scan.at(x as isize, y as isize + 2)));
                }
            }
            high - low >= INKED && step as f64 >= SHARP * (high - low) as f64
        };
        self.breaks_off()
            && failing.iter().filter(sharp).count() as f32 >= READABLE * failing.len() as f32
    }

    /// Moves each tile of a picture of the scan to where its print fits.
    pub fn settle(&self, picture: &mut Gray) {
        let old = picture.clone();
        for t in &self.tiles {
            for y in t.y * TILE..(t.y + 1) * TILE {
                for x in t.x * TILE..(t.x + 1) * TILE {
                    let v = old.sample(x as f64 + t.dx as f64, y as f64 + t.dy as f64);
                    picture.px[y * self.w + x] = v as u8;
                }
            }
        }
    }
}

/// Bilinear, inside the picture.
#[inline]
fn sample(v: &[f32], w: usize, x: f32, y: f32) -> f32 {
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let i = y0 as usize * w + x0 as usize;
    (v[i] * (1.0 - fx) + v[i + 1] * fx) * (1.0 - fy)
        + (v[i + w] * (1.0 - fx) + v[i + w + 1] * fx) * fy
}

/// The sums for a correlation of two sets of values.
#[derive(Default)]
struct Both {
    n: f64,
    a: f64,
    b: f64,
    aa: f64,
    bb: f64,
    ab: f64,
}

impl Both {
    fn add(&mut self, a: f32, b: f32) {
        let (a, b) = (a as f64, b as f64);
        self.n += 1.0;
        self.a += a;
        self.b += b;
        self.aa += a * a;
        self.bb += b * b;
        self.ab += a * b;
    }

    /// The correlation, and 0 when one side is flat.
    fn correlation(&self) -> f32 {
        let a = self.aa - self.a * self.a / self.n;
        let b = self.bb - self.b * self.b / self.n;
        if a / self.n < 2e-4 || b / self.n < 2e-5 {
            0.0
        } else {
            ((self.ab - self.a * self.b / self.n) / (a * b).sqrt()) as f32
        }
    }
}

struct Window<'a> {
    seen: &'a [f32],
    w: usize,
    x: usize,
    y: usize,
}

impl Window<'_> {
    /// The correlation with `model` at a whole shift, on every other pixel.
    fn at(&self, model: &[f32], dx: i32, dy: i32) -> f32 {
        let mut sums = Both::default();
        for y in (self.y..self.y + WIN).step_by(2) {
            let a = &model[y * self.w + self.x..][..WIN];
            let row = (y as i32 + dy) as usize * self.w;
            let b = &self.seen[row + (self.x as i32 + dx) as usize..][..WIN];
            for x in (0..WIN).step_by(2) {
                sums.add(a[x], b[x]);
            }
        }
        sums.correlation()
    }

    /// Gauss-Newton on shift, offset and gain: the shift to a part of a pixel,
    /// and the correlation there.
    fn refine(&self, model: &[f32], mut dx: f32, mut dy: f32) -> (f32, f32, f32) {
        let (w, seen) = (self.w, self.seen);
        let mut fit = 0.0;
        for round in 0..5 {
            let mut a = [[0.0f64; 4]; 4];
            let mut b = [0.0f64; 4];
            let mut sums = Both::default();
            for y in self.y..self.y + WIN {
                for x in self.x..self.x + WIN {
                    let (px, py) = (x as f32 + dx, y as f32 + dy);
                    let v = sample(seen, w, px, py);
                    let gx = (sample(seen, w, px + 1.0, py) - sample(seen, w, px - 1.0, py)) * 0.5;
                    let gy = (sample(seen, w, px, py + 1.0) - sample(seen, w, px, py - 1.0)) * 0.5;
                    let q = model[y * w + x];
                    // v + gx ddx + gy ddy = offset + gain q
                    let row = [gx as f64, gy as f64, -1.0, -(q as f64)];
                    for i in 0..4 {
                        b[i] -= row[i] * v as f64;
                        for j in i..4 {
                            a[i][j] += row[i] * row[j];
                        }
                    }
                    sums.add(q, v);
                }
            }
            fit = sums.correlation();
            if round == 4 {
                break;
            }
            let upper = a;
            for (i, row) in a.iter_mut().enumerate() {
                for (j, v) in row.iter_mut().enumerate().take(i) {
                    *v = upper[j][i];
                }
            }
            // A flat window must not run off.
            a[0][0] += 2e-4 * sums.n;
            a[1][1] += 2e-4 * sums.n;
            let Some(d) = fit::solve(a, b) else {
                break;
            };
            if !(d[0].is_finite() && d[1].is_finite()) {
                break;
            }
            let (ux, uy) = (
                (d[0] as f32).clamp(-1.0, 1.0),
                (d[1] as f32).clamp(-1.0, 1.0),
            );
            dx = (dx + ux).clamp(-SHIFT, SHIFT);
            dy = (dy + uy).clamp(-SHIFT, SHIFT);
            if ux.abs().max(uy.abs()) < 0.02 && round > 0 {
                break;
            }
        }
        (dx, dy, fit)
    }

    fn find(&self, model: &[f32]) -> (f32, f32, f32) {
        let still = self.at(model, 0, 0);
        let mut best = (still, 0, 0);
        if still < FITS {
            for dy in (-REACH..=REACH).step_by(2) {
                for dx in (-REACH..=REACH).step_by(2) {
                    let c = self.at(model, dx, dy);
                    if c > best.0 {
                        best = (c, dx, dy);
                    }
                }
            }
            // A shift must pay for itself.
            if best.0 < still + GAIN {
                best = (still, 0, 0);
            }
        }
        self.refine(model, best.1 as f32, best.2 as f32)
    }
}

/// Fits each tile of print of `reference` to `scan`, which lies on its grid.
pub fn compare(reference: &Gray, scan: &Gray, masked: &[bool]) -> Glyphs {
    let (w, h) = (reference.w, reference.h);
    // Darkness from 0 to 1; the print a little heavier, as toner spreads.
    let weight: [f32; 256] = std::array::from_fn(|v| 1.0 - (v as f32 / 255.0).powf(TONER));
    let print: Vec<f32> = reference.px.iter().map(|&v| weight[v as usize]).collect();
    let seen: Vec<f32> = scan.px.iter().map(|&v| 1.0 - v as f32 / 255.0).collect();
    let mut places = Vec::new();
    for ty in 0..h / TILE {
        for tx in 0..w / TILE {
            let (x, y) = (tx * TILE, ty * TILE);
            if x < PAD || y < PAD || x + TILE + PAD >= w || y + TILE + PAD >= h {
                continue;
            }
            let (mut low, mut high, mut hidden) = (1.0f32, 0.0f32, false);
            for j in y - 6..y + TILE + 6 {
                for i in x - 12..x + TILE + 12 {
                    low = low.min(print[j * w + i]);
                    high = high.max(print[j * w + i]);
                    hidden |= masked[j * w + i];
                }
            }
            if high - low > 0.25 && !hidden {
                places.push((tx, ty));
            }
        }
    }
    let window = |x: usize, y: usize| Window {
        seen: &seen,
        w,
        x: x * TILE - LEFT,
        y: y * TILE - LEFT,
    };
    // One blur for the page: the one that fits a sample of the tiles best.
    let mut model = Vec::new();
    let mut best = -1.0;
    for sigma in [0.7, 1.0, 1.3, 1.7] {
        if places.is_empty() {
            break;
        }
        let blurred = blur(&print, w, h, sigma);
        let mut fits: Vec<f32> = places
            .iter()
            .step_by((places.len() / 24).max(1))
            .map(|&(x, y)| window(x, y).find(&blurred).2)
            .collect();
        fits.sort_by(f32::total_cmp);
        let middle = fits[fits.len() / 2];
        if middle > best {
            (best, model) = (middle, blurred);
        }
    }
    let mut tiles: Vec<Tile> = places
        .iter()
        .map(|&(x, y)| {
            let (dx, dy, fit) = window(x, y).find(&model);
            Tile { x, y, dx, dy, fit }
        })
        .collect();
    keep_to_neighbours(&mut tiles, w / TILE, h / TILE);
    let left = left_over(&seen, &model, &tiles, w, h);
    Glyphs { w, tiles, left }
}

/// A tile that fits poorly, or stands far from the ones around it, takes their
/// median.
fn keep_to_neighbours(tiles: &mut [Tile], gw: usize, gh: usize) {
    let mut grid = vec![None; gw * gh];
    for t in tiles.iter() {
        grid[t.y * gw + t.x] = (t.fit > SURE).then_some((t.dx, t.dy));
    }
    for t in tiles {
        let (mut xs, mut ys) = (Vec::new(), Vec::new());
        // Further out where there is little print.
        for reach in [4usize, 12, 40] {
            xs.clear();
            ys.clear();
            for j in t.y.saturating_sub(reach)..(t.y + reach + 1).min(gh) {
                for i in t.x.saturating_sub(reach)..(t.x + reach + 1).min(gw) {
                    if let Some((dx, dy)) = grid[j * gw + i] {
                        xs.push(dx);
                        ys.push(dy);
                    }
                }
            }
            if xs.len() >= 5 {
                break;
            }
        }
        if xs.is_empty() {
            (t.dx, t.dy) = (0.0, 0.0);
            continue;
        }
        xs.sort_by(f32::total_cmp);
        ys.sort_by(f32::total_cmp);
        let (x, y) = (xs[xs.len() / 2], ys[ys.len() / 2]);
        if !(t.fit > GOOD && (t.dx - x).abs() < MOST && (t.dy - y).abs() < MOST) {
            (t.dx, t.dy) = (x, y);
        }
    }
}

/// What the scan has beyond the fitted print, as means of 3 by 3 pixels.
fn left_over(seen: &[f32], model: &[f32], tiles: &[Tile], w: usize, h: usize) -> Vec<f32> {
    let mut rest = vec![0f32; w * h];
    for t in tiles {
        let (x0, y0) = (t.x * TILE - LEFT, t.y * TILE - LEFT);
        let moved = |x: usize, y: usize| sample(seen, w, x as f32 + t.dx, y as f32 + t.dy);
        // Offset and gain of the window, within what paper and toner can do.
        let mut sums = Both::default();
        let (mut low, mut high) = (1.0f32, 0.0f32);
        for y in (y0..y0 + WIN).step_by(2) {
            for x in (x0..x0 + WIN).step_by(2) {
                let p = model[y * w + x];
                sums.add(p, moved(x, y));
                low = low.min(p);
                high = high.max(p);
            }
        }
        let vary = sums.aa - sums.a * sums.a / sums.n;
        let gain = if vary / sums.n > 1e-3 {
            ((sums.ab - sums.a * sums.b / sums.n) / vary).clamp(0.7, 1.4)
        } else {
            1.0
        };
        let offset = ((sums.b - gain * sums.a) / sums.n).clamp(-0.12, 0.12) as f32;
        let gain = gain as f32;
        let contrast = (gain * (high - low)).max(0.35);
        for y in t.y * TILE..(t.y + 1) * TILE {
            for x in t.x * TILE..(t.x + 1) * TILE {
                rest[y * w + x] = (moved(x, y) - offset - gain * model[y * w + x]) / contrast;
            }
        }
    }
    let mut out = vec![0f32; w * h];
    for y in 1..h.saturating_sub(1) {
        for x in 1..w.saturating_sub(1) {
            let sum: f32 = (y - 1..=y + 1)
                .map(|j| rest[j * w + x - 1..j * w + x + 2].iter().sum::<f32>())
                .sum();
            out[y * w + x] = sum / 9.0;
        }
    }
    out
}
