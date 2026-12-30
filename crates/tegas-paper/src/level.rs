//! Where the original is one even tone, paper or a filled area, the scan must
//! be that tone too: light ink added to paper and lighter print on a dark area
//! are found by how far they are from the level around them.

use crate::ink::Ink;
use crate::regions::Sums;

/// Neighbouring pixels of the original further apart than this are an edge.
const EDGE: u8 = 8;
/// An even place has no edge within this many pixels (0.5 mm): blur and the fit
/// move print that far.
const CLEAR: usize = 6;
/// The side of the cells in which the level is taken: 8 mm, and 3 by 3 of them
/// are pooled, so that added text stays the smaller part.
const CELL: usize = 96;
/// Tones of the original that have their own level.
const TONES: usize = 8;
/// Fewer even pixels than this around a place give no level.
const FEW: u32 = 150;
/// The least difference from the level that counts. Paper noise, JPEG and what
/// is left of a shadow stay under it; tuned on the tuning half.
const LEAST: u32 = 35;
/// A noisy page raises the limit, but not above this.
const MOST: u32 = 55;
/// White paper of the original is never expected darker than this.
const PAPER: u8 = 232;

/// The pixels of even places that are darker or lighter than the level there.
pub fn odd(ink: &Ink, sure: impl Fn(usize) -> bool) -> Vec<bool> {
    let (w, h) = (ink.reference.w, ink.reference.h);
    let r = &ink.reference.px;
    let edges: Vec<bool> = (0..w * h)
        .map(|i| {
            (i % w + 1 < w && r[i].abs_diff(r[i + 1]) > EDGE)
                || (i / w + 1 < h && r[i].abs_diff(r[i + w]) > EDGE)
        })
        .collect();
    let edges = Sums::new(&edges, w, h);
    // 0 for a place that is not looked at; else the mean of 3 by 3 pixels.
    let mut seen = vec![0u8; w * h];
    let mut even = vec![false; w * h];
    let s = &ink.scan.px;
    for y in CLEAR..h.saturating_sub(CLEAR + 1) {
        for x in CLEAR..w.saturating_sub(CLEAR + 1) {
            let i = y * w + x;
            if sure(i) && edges.of([x - CLEAR, y - CLEAR, x + CLEAR + 1, y + CLEAR + 1]) == 0 {
                let sum: u32 = (y - 1..=y + 1)
                    .flat_map(|j| &s[j * w + x - 1..j * w + x + 2])
                    .map(|&v| v as u32)
                    .sum();
                seen[i] = (sum / 9) as u8;
                even[i] = true;
            }
        }
    }
    let (gw, gh) = (w.div_ceil(CELL), h.div_ceil(CELL));
    let mut hist = vec![0u32; gw * gh * TONES * 256];
    let tone = |i: usize| r[i] as usize * TONES / 256;
    let cell = |i: usize| i / w / CELL * gw + i % w / CELL;
    for i in (0..w * h).filter(|&i| even[i]) {
        hist[(cell(i) * TONES + tone(i)) * 256 + seen[i] as usize] += 1;
    }
    let levels: Vec<Option<u8>> = (0..gw * gh * TONES)
        .map(|k| {
            let (c, t) = (k / TONES, k % TONES);
            let (cx, cy) = (c % gw, c / gw);
            let mut pooled = [0u32; 256];
            for y in cy.saturating_sub(1)..(cy + 2).min(gh) {
                for x in cx.saturating_sub(1)..(cx + 2).min(gw) {
                    let from = &hist[((y * gw + x) * TONES + t) * 256..][..256];
                    pooled.iter_mut().zip(from).for_each(|(a, b)| *a += b);
                }
            }
            middle(&pooled, 2).filter(|_| pooled.iter().sum::<u32>() >= FEW)
        })
        .collect();
    let off: Vec<u8> = (0..w * h)
        .map(|i| {
            if !even[i] {
                return 0;
            }
            let level = levels[cell(i) * TONES + tone(i)];
            let level = if r[i] >= 250 {
                Some(level.unwrap_or(255).max(PAPER))
            } else {
                level
            };
            level.map_or(0, |l| l.abs_diff(seen[i]))
        })
        .collect();
    // The noise of the page: three quarters of its even pixels are within this.
    let mut spread = [0u32; 256];
    for i in (0..w * h).filter(|&i| even[i]) {
        spread[off[i] as usize] += 1;
    }
    let limit = (6 * middle(&spread, 4).unwrap_or(0) as u32).clamp(LEAST, MOST);
    off.iter().map(|&v| v as u32 > limit).collect()
}

/// The value that all but one in `part` of a histogram are up to.
fn middle(hist: &[u32; 256], part: u32) -> Option<u8> {
    let total: u32 = hist.iter().sum();
    let mut seen = 0;
    (total > 0).then(|| {
        (0..256)
            .find(|&v| {
                seen += hist[v];
                seen >= total - total / part
            })
            .unwrap_or(255) as u8
    })
}
