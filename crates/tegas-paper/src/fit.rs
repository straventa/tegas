//! The coarse fit: which part of the scan each part of the page is.

use crate::image::Gray;
use crate::MM;

/// A projective map, on coordinates divided by 1000.
pub type H = [f64; 8];
pub type Point = (f64, f64);
pub type Pair = (Point, Point);

pub fn apply(h: &H, x: f64, y: f64) -> Point {
    let (u, v) = (x / 1000.0, y / 1000.0);
    let d = h[6] * u + h[7] * v + 1.0;
    (
        (h[0] * u + h[1] * v + h[2]) / d * 1000.0,
        (h[3] * u + h[4] * v + h[5]) / d * 1000.0,
    )
}

pub fn solve<const N: usize>(mut a: [[f64; N]; N], mut b: [f64; N]) -> Option<[f64; N]> {
    for c in 0..N {
        let p = (c..N).max_by(|&i, &j| a[i][c].abs().total_cmp(&a[j][c].abs()))?;
        if a[p][c].is_nan() || a[p][c].abs() < 1e-12 {
            return None;
        }
        a.swap(c, p);
        b.swap(c, p);
        for r in 0..N {
            if r != c {
                let f = a[r][c] / a[c][c];
                for k in c..N {
                    a[r][k] -= f * a[c][k];
                }
                b[r] -= f * b[c];
            }
        }
    }
    let mut x = [0.0; N];
    for i in 0..N {
        x[i] = b[i] / a[i][i];
    }
    Some(x)
}

#[derive(Clone, Copy, PartialEq)]
pub enum Model {
    /// Turn, scale and shift.
    Similarity,
    Affine,
    Projective,
}

pub fn least_squares(pairs: &[Pair], model: Model) -> Option<H> {
    let (mut a, mut b) = ([[0.0; 8]; 8], [0.0; 8]);
    for &((x, y), (u, v)) in pairs {
        let (x, y, u, v) = (x / 1000.0, y / 1000.0, u / 1000.0, v / 1000.0);
        let rows = match model {
            Model::Similarity => [
                ([x, -y, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0], u),
                ([y, x, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0], v),
            ],
            Model::Affine => [
                ([x, y, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0], u),
                ([0.0, 0.0, 0.0, x, y, 1.0, 0.0, 0.0], v),
            ],
            Model::Projective => [
                ([x, y, 1.0, 0.0, 0.0, 0.0, -x * u, -y * u], u),
                ([0.0, 0.0, 0.0, x, y, 1.0, -x * v, -y * v], v),
            ],
        };
        for (r, t) in rows {
            for i in 0..8 {
                b[i] += r[i] * t;
                for j in 0..8 {
                    a[i][j] += r[i] * r[j];
                }
            }
        }
    }
    let unused = match model {
        Model::Similarity => 4..8,
        Model::Affine => 6..8,
        Model::Projective => 8..8,
    };
    for i in unused {
        a[i][i] = 1.0;
    }
    let s = solve(a, b)?;
    Some(match model {
        Model::Similarity => [s[0], -s[1], s[2], s[1], s[0], s[3], 0.0, 0.0],
        _ => s,
    })
}

/// The richest model that the spread of the points can hold.
fn model(pairs: &[Pair]) -> Model {
    let n = pairs.len() as f64;
    let spread = |f: fn(&Pair) -> f64| {
        let mean = pairs.iter().map(f).sum::<f64>() / n;
        (pairs.iter().map(|p| (f(p) - mean).powi(2)).sum::<f64>() / n).sqrt()
    };
    let least = spread(|p| p.0 .0).min(spread(|p| p.0 .1));
    if pairs.len() >= 12 && least > 30.0 * MM {
        Model::Projective
    } else if pairs.len() >= 8 && least > 12.0 * MM {
        Model::Affine
    } else {
        Model::Similarity
    }
}

/// Least squares that leaves out the pairs far off the others.
fn robust(all: &[Pair], start: H, floor: f64) -> H {
    let mut h = start;
    let residual = |h: &H, p: &Pair| {
        let q = apply(h, p.0 .0, p.0 .1);
        (q.0 - p.1 .0).hypot(q.1 - p.1 .1)
    };
    for round in 0..6 {
        let mut r: Vec<f64> = all.iter().map(|p| residual(&h, p)).collect();
        r.sort_by(f64::total_cmp);
        // The first rounds are generous: the start may be far off at an edge.
        let wide = [8.0, 4.0, 2.0].get(round).copied().unwrap_or(1.0);
        let cut = (2.5 * r[r.len() / 2]).max(floor * wide);
        let kept: Vec<Pair> = all
            .iter()
            .filter(|p| residual(&h, p) <= cut)
            .copied()
            .collect();
        if kept.len() < 4 {
            break;
        }
        match least_squares(&kept, model(&kept)) {
            Some(n) => h = n,
            None => break,
        }
    }
    h
}

/// A square of the original, ready to be searched for.
pub struct Block {
    x: usize,
    y: usize,
    size: usize,
    points: Vec<(u32, u32, f64)>,
    variance: f64,
    /// Whether the print in it says where it is along x and along y: a block of
    /// a single rule does not, along the rule.
    pub holds: (bool, bool),
}

impl Block {
    pub fn new(a: &Gray, x: usize, y: usize, size: usize, stride: usize) -> Option<Block> {
        let mut points = Vec::with_capacity((size / stride + 1).pow(2));
        let (mut sum, mut gx, mut gy) = (0.0, 0.0, 0.0);
        for j in (0..size).step_by(stride) {
            for i in (0..size).step_by(stride) {
                let (px, py) = ((x + i) as isize, (y + j) as isize);
                let v = a.at(px, py) as f64;
                sum += v;
                gx += (a.at(px + 1, py) as f64 - v).powi(2);
                gy += (a.at(px, py + 1) as f64 - v).powi(2);
                points.push((i as u32, j as u32, v));
            }
        }
        let n = points.len() as f64;
        let mean = sum / n;
        let mut variance = 0.0;
        for p in &mut points {
            p.2 -= mean;
            variance += p.2 * p.2;
        }
        let holds = (
            gx > 0.3 * gy && gx / n > 20.0,
            gy > 0.3 * gx && gy / n > 20.0,
        );
        (variance / n >= 120.0).then_some(Block {
            x,
            y,
            size,
            points,
            variance,
            holds,
        })
    }

    /// Normalised correlation with `b`, moved by (dx, dy).
    fn score(&self, b: &Gray, dx: isize, dy: isize) -> f64 {
        let (x, y) = (self.x as isize + dx, self.y as isize + dy);
        let size = self.size as isize;
        let (mut s, mut ss, mut sa) = (0.0, 0.0, 0.0);
        let mut add = |v: u8, a: f64| {
            let v = v as f64;
            s += v;
            ss += v * v;
            sa += v * a;
        };
        if x >= 0 && y >= 0 && x + size <= b.w as isize && y + size <= b.h as isize {
            let base = y as usize * b.w + x as usize;
            for &(i, j, a) in &self.points {
                add(b.px[base + j as usize * b.w + i as usize], a);
            }
        } else {
            for &(i, j, a) in &self.points {
                add(b.at(x + i as isize, y + j as isize), a);
            }
        }
        let spread = ss - s * s / self.points.len() as f64;
        if spread <= 1.0 {
            0.0
        } else {
            sa / (self.variance * spread).sqrt()
        }
    }

    /// The offset with the best correlation within `radius`, with its part of
    /// a pixel, and the correlation.
    pub fn search(&self, b: &Gray, radius: isize) -> (f64, f64, f64) {
        let mut best = (self.score(b, 0, 0), 0, 0);
        for dy in (-radius..=radius).step_by(2) {
            for dx in (-radius..=radius).step_by(2) {
                let c = self.score(b, dx, dy);
                if c > best.0 {
                    best = (c, dx, dy);
                }
            }
        }
        let (_, cx, cy) = best;
        for dy in cy - 1..=cy + 1 {
            for dx in cx - 1..=cx + 1 {
                let c = self.score(b, dx, dy);
                if c > best.0 {
                    best = (c, dx, dy);
                }
            }
        }
        let (c, dx, dy) = best;
        let part = |l: f64, r: f64| {
            let d = l - 2.0 * c + r;
            if d < -1e-9 {
                (0.5 * (l - r) / d).clamp(-0.5, 0.5)
            } else {
                0.0
            }
        };
        (
            dx as f64 + part(self.score(b, dx - 1, dy), self.score(b, dx + 1, dy)),
            dy as f64 + part(self.score(b, dx, dy - 1), self.score(b, dx, dy + 1)),
            c,
        )
    }
}

/// The scan on the grid of the original, `k` of its pixels to one here.
fn warp_small(scan: &Gray, h: &H, k: usize, w: usize, height: usize) -> Gray {
    let mut out = Gray::new(w, height, 255);
    for y in 0..height {
        for x in 0..w {
            let mut s = 0.0;
            for (ox, oy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                let p = apply(
                    h,
                    (x as f64 + ox) * k as f64 - 0.5,
                    (y as f64 + oy) * k as f64 - 0.5,
                );
                s += scan.sample(p.0, p.1);
            }
            out.px[y * w + x] = (s / 4.0) as u8;
        }
    }
    out
}

/// One pass: matches blocks of the original at 1/k within `reach` of `near`
/// and refits. Gives the new map and how many blocks matched.
#[allow(clippy::too_many_arguments)]
fn pass(
    r: &Gray,
    scan: &Gray,
    h: H,
    k: usize,
    size: usize,
    radius: isize,
    near: Point,
    reach: f64,
    corners: &[Pair],
) -> (H, usize) {
    let warped = warp_small(scan, &h, k, r.w, r.h);
    let step = size * 3 / 4;
    let mut pairs: Vec<Pair> = corners.to_vec();
    let centre = |v: usize| (v as f64 + (size as f64 - 1.0) / 2.0 + 0.5) * k as f64 - 0.5;
    let mut used = 0;
    for y0 in (0..r.h.saturating_sub(size)).step_by(step) {
        for x0 in (0..r.w.saturating_sub(size)).step_by(step) {
            let (cx, cy) = (centre(x0), centre(y0));
            if (cx - near.0).hypot(cy - near.1) > reach {
                continue;
            }
            let Some(block) = Block::new(r, x0, y0, size, 2) else {
                continue;
            };
            if !(block.holds.0 && block.holds.1) {
                continue;
            }
            let (dx, dy, c) = block.search(&warped, radius);
            if c < 0.5 {
                continue;
            }
            used += 1;
            pairs.push(((cx, cy), apply(&h, cx + dx * k as f64, cy + dy * k as f64)));
        }
    }
    if pairs.len() < 4 {
        return (h, used);
    }
    (robust(&pairs, h, 0.7 * k as f64), used)
}

/// The map from the original to the scan. It starts from every pixel of the two
/// codes, once taken flat and once slanted, and from their four corners, and
/// keeps the start that the print of the page matches best.
pub fn from_code(
    reference: &Gray,
    scan: &Gray,
    original: [Point; 4],
    found: [Point; 4],
) -> Option<H> {
    let first: Vec<Pair> = original.iter().copied().zip(found).collect();
    let near = middle_of(&original);
    let (quarter, half) = (reference.shrink(4), reference.shrink(2));
    let mut best: Option<(f64, H)> = None;
    let mut offer = |fit: f64, h: H| {
        // A later start must be clearly better.
        if best.as_ref().is_none_or(|b| fit > b.0 * 1.01 + 0.1) {
            best = Some((fit, h));
        }
    };
    if let Some(affine) = least_squares(&first, Model::Affine) {
        // What a slant costs, and how far off a block may be for each pixel of
        // its distance from the code.
        for (cost, slack) in [(1e9, 0.004), (3.0, 0.025)] {
            let Some(mut h) = whole_code(reference, scan, affine, &original, cost) else {
                continue;
            };
            let corners: Vec<Pair> = original
                .iter()
                .map(|&(x, y)| ((x, y), apply(&h, x, y)))
                .collect();
            for (reach, slack) in [
                (60.0, slack),
                (110.0, slack),
                (180.0, slack),
                (500.0, slack),
                (500.0, 0.01),
                (500.0, 0.0),
            ] {
                h = held(&quarter, scan, h, 4, 48, near, reach * MM, &corners, slack).0;
            }
            let (h, fit) = held(&half, scan, h, 2, 96, near, 500.0 * MM, &corners, 0.0);
            offer(fit, h);
        }
    }
    if let Some(h) = from_corners(reference, scan, original, found) {
        let (_, fit) = held(&half, scan, h, 2, 96, near, 500.0 * MM, &first, 0.0);
        offer(fit, h);
    }
    best.map(|b| b.1)
}

fn middle_of(corners: &[Point; 4]) -> Point {
    (
        corners.iter().map(|p| p.0).sum::<f64>() / 4.0,
        corners.iter().map(|p| p.1).sum::<f64>() / 4.0,
    )
}

/// Like `pass`, but the four corners are never left out. Gives the map and the
/// sum of the correlations of the blocks that matched.
#[allow(clippy::too_many_arguments)]
fn held(
    r: &Gray,
    scan: &Gray,
    h: H,
    k: usize,
    size: usize,
    near: Point,
    reach: f64,
    corners: &[Pair],
    slack: f64,
) -> (H, f64) {
    let warped = warp_small(scan, &h, k, r.w, r.h);
    let step = size * 3 / 4;
    let mut pairs: Vec<Pair> = corners.to_vec();
    let centre = |v: usize| (v as f64 + (size as f64 - 1.0) / 2.0 + 0.5) * k as f64 - 0.5;
    let mut sum = 0.0;
    for y0 in (0..r.h.saturating_sub(size)).step_by(step) {
        for x0 in (0..r.w.saturating_sub(size)).step_by(step) {
            let (cx, cy) = (centre(x0), centre(y0));
            let far = (cx - near.0).hypot(cy - near.1);
            if far > reach {
                continue;
            }
            let Some(block) = Block::new(r, x0, y0, size, 2) else {
                continue;
            };
            if !(block.holds.0 && block.holds.1) {
                continue;
            }
            let radius = 5 + (slack * far / k as f64).min(40.0) as isize;
            let (dx, dy, c) = block.search(&warped, radius);
            if c < 0.6 {
                continue;
            }
            sum += c;
            pairs.push(((cx, cy), apply(&h, cx + dx * k as f64, cy + dy * k as f64)));
        }
    }
    let fixed = corners.len();
    let mut out = h;
    let miss = |h: &H, p: &Pair| {
        let q = apply(h, p.0 .0, p.0 .1);
        (q.0 - p.1 .0).hypot(q.1 - p.1 .1)
    };
    for round in 0..7 {
        if pairs.len() <= fixed {
            break;
        }
        let mut off: Vec<f64> = pairs[fixed..].iter().map(|p| miss(&out, p)).collect();
        off.sort_by(f64::total_cmp);
        let wide = [8.0, 4.0, 2.0].get(round).copied().unwrap_or(1.0);
        let cut = (2.5 * off[off.len() / 2]).max(0.7 * k as f64 * wide);
        let kept: Vec<Pair> = pairs
            .iter()
            .enumerate()
            .filter(|(i, p)| *i < fixed || miss(&out, p) <= cut)
            .map(|p| *p.1)
            .collect();
        if kept.len() <= fixed {
            break;
        }
        let model = if kept.len() >= fixed + 4 {
            Model::Projective
        } else {
            Model::Affine
        };
        match least_squares(&kept, model) {
            Some(n) => out = n,
            None => break,
        }
    }
    (out, sum)
}

/// The map fitted to every pixel of the code (Gauss-Newton), from `start`.
/// `cost` holds the slant down. `None` when the code then matches poorly.
fn whole_code(
    reference: &Gray,
    scan: &Gray,
    start: H,
    corners: &[Point; 4],
    cost: f64,
) -> Option<H> {
    const PAD: f64 = 6.0;
    let low = |f: fn(&Point) -> f64| corners.iter().map(f).fold(f64::MAX, f64::min) - PAD;
    let high = |f: fn(&Point) -> f64| corners.iter().map(f).fold(0.0, f64::max) + PAD;
    let (x0, y0) = (
        low(|p| p.0).max(8.0) as usize,
        low(|p| p.1).max(8.0) as usize,
    );
    let x1 = (high(|p| p.0) as usize).min(reference.w.saturating_sub(8));
    let y1 = (high(|p| p.1) as usize).min(reference.h.saturating_sub(8));
    // A code is some 20 mm; anything else is not worth the work.
    let side = 8..(80.0 * MM) as usize;
    if !side.contains(&x1.saturating_sub(x0)) || !side.contains(&y1.saturating_sub(y0)) {
        return None;
    }
    let (bw, bh) = (x1 - x0 + 8, y1 - y0 + 8);
    let mut print = vec![0f32; bw * bh];
    for y in 0..bh {
        for x in 0..bw {
            print[y * bw + x] =
                1.0 - reference.px[(y0 - 4 + y) * reference.w + x0 - 4 + x] as f32 / 255.0;
        }
    }
    let (cx, cy) = ((x0 + x1) as f64 / 2.0, (y0 + y1) as f64 / 2.0);
    let dark = |x: f64, y: f64| 1.0 - scan.sample(x, y) / 255.0;
    let mut best: Option<(f64, H)> = None;
    for sigma in [0.7, 1.1, 1.6] {
        let model = crate::image::blur(&print, bw, bh, sigma);
        let (mut h, mut score, mut slant) = (start, 0.0, [0.0; 2]);
        for round in 0..12 {
            let mut a = [[0.0; 10]; 10];
            let mut b = [0.0; 10];
            let (mut n, mut sm, mut so, mut mm, mut oo, mut mo) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
            for y in (y0..y1).step_by(2) {
                for x in (x0..x1).step_by(2) {
                    let q = model[(y - y0 + 4) * bw + x - x0 + 4] as f64;
                    let (u, v) = apply(&h, x as f64, y as f64);
                    let o = dark(u, v);
                    let gu = (dark(u + 1.0, v) - dark(u - 1.0, v)) * 0.5;
                    let gv = (dark(u, v + 1.0) - dark(u, v - 1.0)) * 0.5;
                    let (dx, dy) = ((x as f64 - cx) / 100.0, (y as f64 - cy) / 100.0);
                    // A small change of the map (affine, then slant), offset
                    // and gain.
                    let slope = gu * dx + gv * dy;
                    let row = [
                        gu * dx,
                        gu * dy,
                        gu,
                        gv * dx,
                        gv * dy,
                        gv,
                        dx * slope,
                        dy * slope,
                        -1.0,
                        -q,
                    ];
                    for i in 0..10 {
                        b[i] -= row[i] * o;
                        for j in 0..10 {
                            a[i][j] += row[i] * row[j];
                        }
                    }
                    n += 1.0;
                    sm += q;
                    so += o;
                    mm += q * q;
                    oo += o * o;
                    mo += q * o;
                }
            }
            let (vm, vo) = (mm - sm * sm / n, oo - so * so / n);
            score = (mo - sm * so / n) / (vm * vo).sqrt();
            if round == 11 {
                break;
            }
            for (i, row) in a.iter_mut().enumerate().take(8) {
                row[i] *= 1.0 + 1e-6;
            }
            for i in 0..2 {
                a[6 + i][6 + i] += cost;
                b[6 + i] -= cost * slant[i];
            }
            let Some(d) = solve(a, b) else {
                break;
            };
            slant = [slant[0] + d[6], slant[1] + d[7]];
            // An exact map through the corners of the box, moved.
            let moved: Vec<Pair> = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)]
                .iter()
                .map(|&(x, y)| {
                    let (x, y) = (x as f64, y as f64);
                    let (dx, dy) = ((x - cx) / 100.0, (y - cy) / 100.0);
                    let (u, v) = apply(&h, x, y);
                    let w = d[6] * dx + d[7] * dy;
                    (
                        (x, y),
                        (
                            u + d[0] * dx + d[1] * dy + d[2] + w * dx,
                            v + d[3] * dx + d[4] * dy + d[5] + w * dy,
                        ),
                    )
                })
                .collect();
            match least_squares(&moved, Model::Projective) {
                Some(next) => h = next,
                None => break,
            }
            if d[..8].iter().all(|v| v.abs() < 0.002) {
                break;
            }
        }
        if score > 0.8 && best.as_ref().is_none_or(|b| score > b.0) {
            best = Some((score, h));
        }
    }
    best.map(|b| b.1)
}

/// The map starting from the four corners of the two codes. The blocks near the
/// code come first and each pass reaches further, so that a slanted photo is
/// not guessed far from what is known.
fn from_corners(
    reference: &Gray,
    scan: &Gray,
    original: [Point; 4],
    found: [Point; 4],
) -> Option<H> {
    let corners: Vec<Pair> = original.iter().copied().zip(found).collect();
    let mut h = least_squares(&corners, Model::Similarity)?;
    if let Some(p) = least_squares(&corners, Model::Projective) {
        // The four corners of a small code say little about a far edge. Take
        // the slant from them only while it is mild there.
        let far = apply(&p, reference.w as f64 / 2.0, 0.0);
        let plain = apply(&h, reference.w as f64 / 2.0, 0.0);
        if (far.0 - plain.0).hypot(far.1 - plain.1) < 20.0 * MM {
            h = p;
        }
    }
    let near = (
        original.iter().map(|p| p.0).sum::<f64>() / 4.0,
        original.iter().map(|p| p.1).sum::<f64>() / 4.0,
    );
    let quarter = reference.shrink(4);
    for (reach, radius) in [(60.0, 8), (110.0, 8), (180.0, 10), (500.0, 12), (500.0, 5)] {
        h = pass(&quarter, scan, h, 4, 48, radius, near, reach * MM, &corners).0;
    }
    let half = reference.shrink(2);
    Some(pass(&half, scan, h, 2, 96, 5, near, 500.0 * MM, &corners).0)
}

/// The map for a flat scan without a code: the page fills the picture, in one
/// of four turns. `None` when nothing matches.
pub fn without_code(reference: &Gray, scan: &Gray) -> Option<H> {
    let quarter = reference.shrink(4);
    let (w, h) = (reference.w as f64, reference.h as f64);
    let (sw, sh) = (scan.w as f64, scan.h as f64);
    let middle = (w / 2.0, h / 2.0);
    let turns: [[Point; 4]; 4] = [
        [(0.0, 0.0), (sw, 0.0), (sw, sh), (0.0, sh)],
        [(sw, 0.0), (sw, sh), (0.0, sh), (0.0, 0.0)],
        [(sw, sh), (0.0, sh), (0.0, 0.0), (sw, 0.0)],
        [(0.0, sh), (0.0, 0.0), (sw, 0.0), (sw, sh)],
    ];
    let page = [(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)];
    let best = turns
        .iter()
        .filter_map(|t| {
            let pairs: Vec<Pair> = page.iter().copied().zip(*t).collect();
            let start = least_squares(&pairs, Model::Affine)?;
            Some(pass(&quarter, scan, start, 4, 64, 20, middle, 1e9, &[]))
        })
        .max_by_key(|r| r.1)?;
    let (mut map, mut used) = best;
    for radius in [8, 5] {
        (map, used) = pass(&quarter, scan, map, 4, 48, radius, middle, 1e9, &[]);
    }
    if used < 4 {
        return None;
    }
    Some(pass(&reference.shrink(2), scan, map, 2, 96, 5, middle, 1e9, &[]).0)
}
