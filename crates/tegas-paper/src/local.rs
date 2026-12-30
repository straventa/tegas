//! The local fit: what a map of the whole page leaves, such as a bent sheet.

use crate::fit::Block;
use crate::image::Gray;

/// 12 mm blocks, half over each other.
const SIZE: usize = 142;
const STEP: usize = 71;

/// Offsets on a grid over the page.
pub struct Field {
    w: usize,
    h: usize,
    offset: Vec<(f64, f64)>,
}

impl Field {
    pub fn at(&self, x: f64, y: f64) -> (f64, f64) {
        let gx = ((x - SIZE as f64 / 2.0) / STEP as f64).clamp(0.0, (self.w - 1) as f64);
        let gy = ((y - SIZE as f64 / 2.0) / STEP as f64).clamp(0.0, (self.h - 1) as f64);
        let (x0, y0) = (gx as usize, gy as usize);
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let (fx, fy) = (gx - x0 as f64, gy - y0 as f64);
        let get = |x: usize, y: usize| self.offset[y * self.w + x];
        let (a, b, c, d) = (get(x0, y0), get(x1, y0), get(x0, y1), get(x1, y1));
        let mix = |a: f64, b: f64, c: f64, d: f64| {
            (a * (1.0 - fx) + b * fx) * (1.0 - fy) + (c * (1.0 - fx) + d * fx) * fy
        };
        (mix(a.0, b.0, c.0, d.0), mix(a.1, b.1, c.1, d.1))
    }
}

/// How much a bend of the sheet costs against a block that is off it.
const STIFF: f64 = 1.0;

/// How far each block of the original stands from the same place in `warped`,
/// as a smooth sheet: a block far off it, such as a shifted line, stops
/// counting, so that it is not followed and hidden.
pub fn fit(reference: &Gray, warped: &Gray) -> Field {
    let w = reference.w.saturating_sub(SIZE) / STEP + 1;
    let h = reference.h.saturating_sub(SIZE) / STEP + 1;
    let (xs, ys): (Vec<_>, Vec<_>) = (0..w * h)
        .map(|i| {
            let Some(block) = Block::new(reference, i % w * STEP, i / w * STEP, SIZE, 3) else {
                return (None, None);
            };
            let (dx, dy, c) = block.search(warped, 14);
            let good = c > 0.6;
            (
                (good && block.holds.0).then_some(dx),
                (good && block.holds.1).then_some(dy),
            )
        })
        .unzip();
    let offset = smooth(&xs, w, h)
        .into_iter()
        .zip(smooth(&ys, w, h))
        .collect();
    Field { w, h, offset }
}

/// The smoothest sheet through the offsets that agree: second differences cost,
/// and weights fall off with the distance from the sheet. Each round is solved
/// by conjugate gradients.
fn smooth(raw: &[Option<f64>], w: usize, h: usize) -> Vec<f64> {
    let mut sheet = vec![0.0; w * h];
    if raw.iter().flatten().count() < 3 {
        return sheet;
    }
    let apply = |f: &[f64], weight: &[f64]| -> Vec<f64> {
        let mut out: Vec<f64> = f.iter().zip(weight).map(|(f, w)| f * (w + 1e-5)).collect();
        let mut add = |at: [usize; 4], k: [f64; 4], cost: f64| {
            let d: f64 = at.iter().zip(k).map(|(&i, k)| k * f[i]).sum();
            for (&i, k) in at.iter().zip(k) {
                out[i] += cost * d * k;
            }
        };
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                if x + 2 < w {
                    add([i, i + 1, i + 2, i], [1.0, -2.0, 1.0, 0.0], STIFF);
                }
                if y + 2 < h {
                    add([i, i + w, i + 2 * w, i], [1.0, -2.0, 1.0, 0.0], STIFF);
                }
                if x + 1 < w && y + 1 < h {
                    add(
                        [i, i + 1, i + w, i + w + 1],
                        [1.0, -1.0, -1.0, 1.0],
                        2.0 * STIFF,
                    );
                }
            }
        }
        out
    };
    for scale in [6.0f64, 4.0, 2.5, 1.5, 1.0, 1.0] {
        let weight: Vec<f64> = raw
            .iter()
            .zip(&sheet)
            .map(|(r, f)| {
                r.map_or(0.0, |r| {
                    let e = (r - f) / scale;
                    1.0 / (1.0 + e * e).powi(2)
                })
            })
            .collect();
        let target = raw.iter().zip(&weight).map(|(r, w)| r.unwrap_or(0.0) * w);
        let mut rest: Vec<f64> = target
            .zip(apply(&sheet, &weight))
            .map(|(a, b)| a - b)
            .collect();
        let mut step = rest.clone();
        let mut size: f64 = rest.iter().map(|v| v * v).sum();
        for _ in 0..600 {
            if size < 1e-8 {
                break;
            }
            let q = apply(&step, &weight);
            let a = size / step.iter().zip(&q).map(|(a, b)| a * b).sum::<f64>();
            for i in 0..w * h {
                sheet[i] += a * step[i];
                rest[i] -= a * q[i];
            }
            let next: f64 = rest.iter().map(|v| v * v).sum();
            for i in 0..w * h {
                step[i] = rest[i] + next / size * step[i];
            }
            size = next;
        }
    }
    sheet
}
