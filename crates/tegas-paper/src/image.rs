//! Grey and colour pictures.

#[derive(Clone)]
pub struct Gray {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}

impl Gray {
    pub fn new(w: usize, h: usize, value: u8) -> Gray {
        Gray {
            w,
            h,
            px: vec![value; w * h],
        }
    }

    /// The pixel, and white outside the picture.
    #[inline]
    pub fn at(&self, x: isize, y: isize) -> u8 {
        if x < 0 || y < 0 || x >= self.w as isize || y >= self.h as isize {
            255
        } else {
            self.px[y as usize * self.w + x as usize]
        }
    }

    /// Bilinear.
    #[inline]
    pub fn sample(&self, x: f64, y: f64) -> f64 {
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let (x0, y0) = (x0 as isize, y0 as isize);
        let (p, q, r, s) =
            if x0 >= 0 && y0 >= 0 && x0 + 1 < self.w as isize && y0 + 1 < self.h as isize {
                let i = y0 as usize * self.w + x0 as usize;
                (
                    self.px[i],
                    self.px[i + 1],
                    self.px[i + self.w],
                    self.px[i + self.w + 1],
                )
            } else {
                (
                    self.at(x0, y0),
                    self.at(x0.saturating_add(1), y0),
                    self.at(x0, y0.saturating_add(1)),
                    self.at(x0.saturating_add(1), y0.saturating_add(1)),
                )
            };
        let a = p as f64 * (1.0 - fx) + q as f64 * fx;
        let b = r as f64 * (1.0 - fx) + s as f64 * fx;
        a * (1.0 - fy) + b * fy
    }

    /// Each square of `k` pixels as its mean.
    pub fn shrink(&self, k: usize) -> Gray {
        let (w, h) = (self.w / k, self.h / k);
        let mut out = Gray::new(w, h, 0);
        for y in 0..h {
            for x in 0..w {
                let mut sum = 0u32;
                for j in 0..k {
                    let row = (y * k + j) * self.w + x * k;
                    sum += self.px[row..row + k].iter().map(|&v| v as u32).sum::<u32>();
                }
                out.px[y * w + x] = (sum / (k * k) as u32) as u8;
            }
        }
        out
    }
}

/// A Gaussian blur over seven pixels. The three pixels along each edge are left
/// as they are across, and become zero at the top and bottom.
pub fn blur(v: &[f32], w: usize, h: usize, sigma: f32) -> Vec<f32> {
    let k: [f32; 7] =
        std::array::from_fn(|i| (-((i as f32 - 3.0).powi(2)) / (2.0 * sigma * sigma)).exp());
    let sum: f32 = k.iter().sum();
    let k = k.map(|v| v / sum);
    let mut across = v.to_vec();
    for y in 0..h {
        let row = &v[y * w..(y + 1) * w];
        for x in 3..w.saturating_sub(3) {
            across[y * w + x] = row[x - 3..x + 4].iter().zip(k).map(|(v, k)| v * k).sum();
        }
    }
    let mut out = vec![0f32; w * h];
    for y in 3..h.saturating_sub(3) {
        for (i, f) in k.iter().enumerate() {
            let from = &across[(y + i - 3) * w..(y + i - 2) * w];
            for (o, v) in out[y * w..(y + 1) * w].iter_mut().zip(from) {
                *o += v * f;
            }
        }
    }
    out
}

/// A scanned page, three bytes a pixel.
pub struct Rgb {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
    /// How many pixels of the file went into one of these, in each direction.
    pub shrunk: usize,
    /// The part of a pixel of the file in one of these: under 1 when a PDF
    /// picture was drawn larger than it is.
    pub fine: f64,
    /// Where the picture lies, as left, top, right and bottom, when it is not
    /// all of this: a picture on a page of a PDF.
    pub cover: Option<[f64; 4]>,
}

impl Rgb {
    pub fn gray(&self) -> Gray {
        Gray {
            w: self.w,
            h: self.h,
            px: self
                .px
                .as_chunks::<3>()
                .0
                .iter()
                .map(|c| ((c[0] as u32 * 299 + c[1] as u32 * 587 + c[2] as u32 * 114) / 1000) as u8)
                .collect(),
        }
    }

    /// How far each pixel is from grey.
    pub fn chroma(&self) -> Gray {
        Gray {
            w: self.w,
            h: self.h,
            px: self
                .px
                .as_chunks::<3>()
                .0
                .iter()
                .map(|c| c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2]))
                .collect(),
        }
    }

    pub fn sample(&self, x: f64, y: f64) -> [u8; 3] {
        let (x, y) = (x.round(), y.round());
        if x < 0.0 || y < 0.0 || x >= self.w as f64 || y >= self.h as f64 {
            return [255; 3];
        }
        let i = (y as usize * self.w + x as usize) * 3;
        [self.px[i], self.px[i + 1], self.px[i + 2]]
    }
}
