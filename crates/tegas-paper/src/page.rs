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

/// The first QR that starts with `TEGAS`. A small code on a whole page is
/// missed quite often, so it is tried again on each edge and corner of the
/// page, larger, blurred and at fixed thresholds.
pub fn find(g: &Gray) -> Option<Found> {
    let (w, h) = (g.w, g.h);
    // Left, top, width, height: the whole page, the four edges, the four
    // corners.
    let areas = [
        (0, 0, w, h),
        (w / 4, h * 3 / 4, w / 2, h / 4),
        (w / 4, 0, w / 2, h / 4),
        (0, h / 4, w / 4, h / 2),
        (w * 3 / 4, h / 4, w / 4, h / 2),
        (w * 2 / 3, h * 3 / 4, w / 3, h / 4),
        (0, h * 3 / 4, w / 3, h / 4),
        (0, 0, w / 3, h / 4),
        (w * 2 / 3, 0, w / 3, h / 4),
    ];
    let attempt = |area: (usize, usize, usize, usize), way: u8| {
        catch_unwind(AssertUnwindSafe(|| read(g, area, way)))
            .ok()
            .flatten()
    };
    // The edges and corners first: they are cheap, and that is where the code is.
    areas[1..]
        .iter()
        .find_map(|&a| attempt(a, 0))
        .or_else(|| attempt(areas[0], 0))
        .or_else(|| (1..5u8).find_map(|way| areas[1..].iter().find_map(|&a| attempt(a, way))))
}

fn read(g: &Gray, (x0, y0, cw, ch): (usize, usize, usize, usize), way: u8) -> Option<Found> {
    let k = if way == 1 && cw * ch < 4_000_000 {
        2
    } else {
        1
    };
    let at = |x: usize, y: usize| g.at(x as isize, y as isize);
    let mut image = rqrr::PreparedImage::prepare_from_greyscale(cw * k, ch * k, |x, y| {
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
    });
    image.detect_grids().into_iter().find_map(|grid| {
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
    })
}
