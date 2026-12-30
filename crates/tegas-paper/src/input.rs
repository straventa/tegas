//! Reading the original and the scan, within the limits. The scan is hostile
//! input: every size is checked before anything is allocated.

use std::io::Cursor;
use std::panic::{catch_unwind, AssertUnwindSafe};

use hayro::hayro_interpret::InterpreterSettings;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{RenderCache, RenderSettings};

use crate::image::Rgb;
use crate::{guard, pictures, Error, Limits};

/// The longer side of A4 at 300 dpi: scanned PDF pages are drawn to it.
const SCAN_SIDE: f64 = 3508.0;
/// A picture with a longer side than this is shrunk before it is compared.
const MAX_SIDE: usize = 4600;

fn pixels(w: usize, h: usize, limits: &Limits, name: &'static str) -> Result<usize, Error> {
    let n = (w as u64).checked_mul(h as u64);
    match n {
        Some(n) if n <= limits.max_pixels && w < 30_000 && h < 30_000 => Ok(n as usize),
        _ => Err(Error::TooLarge(name)),
    }
}

/// The bounds on a PDF that comes from anyone. Call it before any other reader
/// of PDFs gets the bytes; `name` is what an error calls the file.
pub fn check_pdf(data: &[u8], limits: &Limits, name: &'static str) -> Result<(), Error> {
    if data.len() > limits.max_bytes {
        return Err(Error::TooLarge(name));
    }
    catch_unwind(|| guard::check(data, limits, name)).unwrap_or(Err(Error::Unreadable(name)))
}

pub struct Pdf {
    pdf: hayro::hayro_syntax::Pdf,
    name: &'static str,
}

impl Pdf {
    pub fn open(data: &[u8], limits: &Limits, name: &'static str) -> Result<Pdf, Error> {
        check_pdf(data, limits, name)?;
        let pdf = catch_unwind(|| hayro::hayro_syntax::Pdf::new(data.to_vec()).ok())
            .ok()
            .flatten()
            .ok_or(Error::Unreadable(name))?;
        let n = catch_unwind(AssertUnwindSafe(|| pdf.pages().len()))
            .map_err(|_| Error::Unreadable(name))?;
        if n == 0 {
            return Err(Error::Unreadable(name));
        }
        if n > limits.max_pages {
            return Err(Error::TooLarge(name));
        }
        Ok(Pdf { pdf, name })
    }

    pub fn pages(&self) -> usize {
        self.pdf.pages().len()
    }

    /// One page on white, at 300 dpi.
    pub fn draw(&self, index: usize, limits: &Limits) -> Result<Rgb, Error> {
        self.render(index, limits, |_| 300.0 / 72.0)
    }

    /// The pixels in a point of the pictures of a page, and its longer side in
    /// points.
    fn pictures(&self, index: usize, limits: &Limits) -> Result<Option<(f64, f64)>, Error> {
        catch_unwind(AssertUnwindSafe(|| {
            let page = self
                .pdf
                .pages()
                .get(index)
                .ok_or(Error::Unreadable(self.name))?;
            let (w, h) = page.render_dimensions();
            let layers = self.pdf.xref().has_optional_content_groups();
            Ok(pictures::only(page, limits)
                .filter(|_| !layers)
                .map(|points| (points, f64::from(w.max(h)))))
        }))
        .unwrap_or(Err(Error::Unreadable(self.name)))
    }

    fn render(
        &self,
        index: usize,
        limits: &Limits,
        scale: impl Fn(f64) -> f64,
    ) -> Result<Rgb, Error> {
        let drawn = catch_unwind(AssertUnwindSafe(|| {
            let page = self
                .pdf
                .pages()
                .get(index)
                .ok_or(Error::Unreadable(self.name))?;
            let (w, h) = page.render_dimensions();
            let (w, h) = (w as f64, h as f64);
            if !(w >= 1.0 && h >= 1.0 && w.is_finite() && h.is_finite()) {
                return Err(Error::Unreadable(self.name));
            }
            let s = scale(w.max(h));
            let (pw, ph) = ((w * s).ceil() as usize, (h * s).ceil() as usize);
            pixels(pw, ph, limits, self.name)?;
            let settings = RenderSettings {
                x_scale: s as f32,
                y_scale: s as f32,
                bg_color: WHITE,
                ..Default::default()
            };
            let map = hayro::render(
                page,
                &RenderCache::new(),
                &InterpreterSettings::default(),
                &settings,
            );
            Ok(Rgb {
                w: map.width() as usize,
                h: map.height() as usize,
                px: map
                    .data_as_u8_slice()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .flat_map(|c| [c[0], c[1], c[2]])
                    .collect(),
                shrunk: 1,
                fine: 1.0,
            })
        }));
        drawn.unwrap_or(Err(Error::Unreadable(self.name)))
    }
}

pub enum Scan<'a> {
    Pdf(Pdf),
    Png(&'a [u8]),
    Jpeg(&'a [u8]),
}

impl<'a> Scan<'a> {
    pub fn open(data: &'a [u8], limits: &Limits) -> Result<Scan<'a>, Error> {
        if data.len() > limits.max_bytes {
            return Err(Error::TooLarge("the scan"));
        }
        if data.starts_with(b"%PDF-") {
            Ok(Scan::Pdf(Pdf::open(data, limits, "the scan")?))
        } else if data.starts_with(b"\x89PNG\r\n\x1a\n") {
            Ok(Scan::Png(data))
        } else if data.starts_with(&[0xff, 0xd8, 0xff]) {
            Ok(Scan::Jpeg(data))
        } else if data.get(4..8) == Some(b"ftyp")
            && matches!(
                data.get(8..12),
                Some(b"heic" | b"heix" | b"hevc" | b"mif1" | b"msf1" | b"avif")
            )
        {
            Err(Error::Heic)
        } else {
            Err(Error::UnknownFormat)
        }
    }

    pub fn pages(&self) -> usize {
        match self {
            Scan::Pdf(pdf) => pdf.pages(),
            _ => 1,
        }
    }

    /// One page of the scan, or `None` for a PDF page that holds more than
    /// pictures.
    pub fn page(&self, index: usize, limits: &Limits) -> Result<Option<Rgb>, Error> {
        let picture =
            match self {
                Scan::Pdf(pdf) => {
                    let Some((points, long)) = pdf.pictures(index, limits)? else {
                        return Ok(None);
                    };
                    let mut drawn = pdf.render(index, limits, |long| SCAN_SIDE / long)?;
                    // Pixels of the picture for each pixel of the drawing.
                    drawn.fine = (points * long / SCAN_SIDE).min(1.0);
                    drawn
                }
                Scan::Png(data) => catch_unwind(|| png(data, limits))
                    .unwrap_or(Err(Error::Unreadable("the scan")))?,
                Scan::Jpeg(data) => catch_unwind(|| jpeg(data, limits))
                    .unwrap_or(Err(Error::Unreadable("the scan")))?,
            };
        if picture.w < 200 || picture.h < 200 {
            return Err(Error::Unreadable("a scan of under 200 pixels"));
        }
        Ok(Some(shrink(picture)))
    }
}

fn png(data: &[u8], limits: &Limits) -> Result<Rgb, Error> {
    let bad = |_| Error::Unreadable("the PNG picture");
    let most = usize::try_from(limits.max_pixels.saturating_mul(8)).unwrap_or(usize::MAX);
    let mut decoder = png::Decoder::new_with_limits(Cursor::new(data), png::Limits { bytes: most });
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(bad)?;
    let (w, h) = (reader.info().width as usize, reader.info().height as usize);
    pixels(w, h, limits, "a page of the scan")?;
    let size = reader
        .output_buffer_size()
        .ok_or(Error::TooLarge("the scan"))?;
    let mut buf = vec![0; size];
    let info = reader.next_frame(&mut buf).map_err(bad)?;
    let n = info.color_type.samples();
    let alpha = n == 2 || n == 4;
    let px = buf[..info.buffer_size()]
        .chunks_exact(n)
        .flat_map(|c| {
            let rgb = if n < 3 { [c[0]; 3] } else { [c[0], c[1], c[2]] };
            // A transparent pixel is paper.
            let a = if alpha { c[n - 1] as u32 } else { 255 };
            rgb.map(|v| ((v as u32 * a + 255 * (255 - a)) / 255) as u8)
        })
        .collect();
    Ok(Rgb {
        w,
        h,
        px,
        shrunk: 1,
        fine: 1.0,
    })
}

fn jpeg(data: &[u8], limits: &Limits) -> Result<Rgb, Error> {
    use zune_jpeg::zune_core::{
        bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions,
    };
    let bad = |_| Error::Unreadable("the JPEG picture");
    let options = DecoderOptions::default()
        .jpeg_set_out_colorspace(ColorSpace::RGB)
        .set_max_width(30_000)
        .set_max_height(30_000);
    let mut decoder = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(data), options);
    decoder.decode_headers().map_err(bad)?;
    let (w, h) = decoder
        .dimensions()
        .ok_or(Error::Unreadable("the JPEG picture"))?;
    let n = pixels(w, h, limits, "a page of the scan")?;
    let px = decoder.decode().map_err(bad)?;
    if Some(px.len()) != n.checked_mul(3) {
        return Err(Error::Unreadable("the JPEG picture"));
    }
    Ok(Rgb {
        w,
        h,
        px,
        shrunk: 1,
        fine: 1.0,
    })
}

fn shrink(p: Rgb) -> Rgb {
    let k = p.w.max(p.h).div_ceil(MAX_SIDE);
    if k <= 1 {
        return p;
    }
    let (w, h) = (p.w / k, p.h / k);
    let mut px = vec![0; w * h * 3];
    for y in 0..h {
        for x in 0..w {
            for c in 0..3 {
                let mut sum = 0u32;
                for j in 0..k {
                    for i in 0..k {
                        sum += p.px[((y * k + j) * p.w + x * k + i) * 3 + c] as u32;
                    }
                }
                px[(y * w + x) * 3 + c] = (sum / (k * k) as u32) as u8;
            }
        }
    }
    Rgb {
        w,
        h,
        px,
        shrunk: k,
        fine: p.fine,
    }
}
