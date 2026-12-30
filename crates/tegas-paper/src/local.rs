//! The local fit: what a map of the whole page leaves, such as a bent sheet.

use crate::fit::Block;
use crate::image::Gray;
use crate::MM;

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

/// The offset of a block, along each axis that its print says something of.
type Offset = (Option<f64>, Option<f64>);

/// How far each block of the original stands from the same place in `warped`.
/// A block may not leave the median of its neighbours by more than 0.5 mm, so
/// that a shifted line is not followed and hidden.
pub fn fit(reference: &Gray, warped: &Gray) -> Field {
    let w = reference.w.saturating_sub(SIZE) / STEP + 1;
    let h = reference.h.saturating_sub(SIZE) / STEP + 1;
    let raw: Vec<Offset> = (0..w * h)
        .map(|i| {
            let Some(block) = Block::new(reference, i % w * STEP, i / w * STEP, SIZE, 3) else {
                return (None, None);
            };
            let (dx, dy, c) = block.search(warped, 14);
            let good = c > 0.5;
            (
                (good && block.holds.0).then_some(dx),
                (good && block.holds.1).then_some(dy),
            )
        })
        .collect();
    let median = |mut v: Vec<f64>| {
        v.sort_by(f64::total_cmp);
        v.get(v.len() / 2).copied()
    };
    // The median of the blocks around, further out where there is little print.
    let around = |i: usize, pick: fn(&Offset) -> Option<f64>| {
        let (x, y) = (i % w, i / w);
        for reach in [2, 5, w.max(h)] {
            let near: Vec<f64> = (y.saturating_sub(reach)..(y + reach + 1).min(h))
                .flat_map(|j| {
                    (x.saturating_sub(reach)..(x + reach + 1).min(w)).map(move |k| j * w + k)
                })
                .filter_map(|j| pick(&raw[j]))
                .collect();
            if near.len() >= 3 {
                return median(near).unwrap_or(0.0);
            }
        }
        0.0
    };
    let most = 0.5 * MM;
    let offset = (0..w * h)
        .map(|i| {
            let m = (around(i, |p| p.0), around(i, |p| p.1));
            let x = raw[i].0.filter(|v| (v - m.0).abs() <= most).unwrap_or(m.0);
            let y = raw[i].1.filter(|v| (v - m.1).abs() <= most).unwrap_or(m.1);
            (x, y)
        })
        .collect();
    Field { w, h, offset }
}
