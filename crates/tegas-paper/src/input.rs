//! Reading the original and the scan, within the limits. The scan is hostile
//! input: every size is checked before anything is allocated.

use std::io::Cursor;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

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
        // A JPEG of no rows makes the decoder take gigabytes.
        Some(0) => Err(Error::Unreadable(name)),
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

    /// The original, whose pages are drawn: also held to what drawing them
    /// decodes.
    pub fn original(data: &[u8], limits: &Limits) -> Result<Pdf, Error> {
        let pdf = Pdf::open(data, limits, "the original PDF")?;
        let fits = catch_unwind(AssertUnwindSafe(|| pictures::bounded(&pdf.pdf, limits)));
        match fits {
            Ok(Ok(())) => Ok(pdf),
            Ok(Err(why)) => Err(why.error(pdf.name)),
            Err(_) => Err(Error::Unreadable(pdf.name)),
        }
    }

    pub fn pages(&self) -> usize {
        self.pdf.pages().len()
    }

    /// One page on white, at 300 dpi. A page of which not everything can be
    /// drawn is an error.
    pub fn draw(&self, index: usize, limits: &Limits) -> Result<Rgb, Error> {
        let (page, whole) = self.render(index, limits, |_| 300.0 / 72.0)?;
        whole.then_some(page).ok_or(Error::Unreadable(self.name))
    }

    /// The one picture of a page of a scan, and the longer side of the page in
    /// points.
    fn picture(
        &self,
        index: usize,
        limits: &Limits,
    ) -> Result<Option<(pictures::Placed, f64)>, Error> {
        catch_unwind(AssertUnwindSafe(|| {
            let page = self
                .pdf
                .pages()
                .get(index)
                .ok_or(Error::Unreadable(self.name))?;
            let (w, h) = page.render_dimensions();
            Ok(pictures::only(page, limits)
                .filter(|_| pictures::plain_catalog(&self.pdf))
                .map(|placed| (placed, f64::from(w.max(h)))))
        }))
        .unwrap_or(Err(Error::Unreadable(self.name)))
    }

    /// Whether the picture of a page came out of hayro at the size it says.
    fn drawn_whole(&self, index: usize) -> bool {
        catch_unwind(AssertUnwindSafe(|| {
            self.pdf
                .pages()
                .get(index)
                .is_some_and(pictures::drawn_whole)
        }))
        .unwrap_or(false)
    }

    /// Where the picture lies in the drawing of the page at `scale`: left, top,
    /// right and bottom, in pixels.
    fn cover(&self, index: usize, placed: &pictures::Placed, scale: f64) -> Option<[f64; 4]> {
        let page = self.pdf.pages().get(index)?;
        let t = page.initial_transform(true).as_coeffs();
        let [a, b] = placed.corners.map(|(x, y)| {
            (
                scale * (t[0] * x + t[2] * y + t[4]),
                scale * (t[1] * x + t[3] * y + t[5]),
            )
        });
        Some([a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1)])
    }

    fn render(
        &self,
        index: usize,
        limits: &Limits,
        scale: impl Fn(f64) -> f64,
    ) -> Result<(Rgb, bool), Error> {
        // hayro leaves out a picture or a font that it cannot read, and only
        // says so here.
        let failed = Arc::new(AtomicBool::new(false));
        let sink = failed.clone();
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
                &InterpreterSettings {
                    warning_sink: Arc::new(move |_| sink.store(true, Ordering::Relaxed)),
                    ..Default::default()
                },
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
                cover: None,
            })
        }));
        let drawn = drawn.unwrap_or(Err(Error::Unreadable(self.name)))?;
        Ok((drawn, !failed.load(Ordering::Relaxed)))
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

    /// One page of the scan, or `None` for a PDF page that holds more than one
    /// picture, or whose picture cannot be decoded.
    pub fn page(&self, index: usize, limits: &Limits) -> Result<Option<Rgb>, Error> {
        let picture =
            match self {
                Scan::Pdf(pdf) => {
                    let Some((placed, long)) = pdf.picture(index, limits)? else {
                        return Ok(None);
                    };
                    let scale = SCAN_SIDE / long;
                    let (mut drawn, whole) = pdf.render(index, limits, |_| scale)?;
                    if !whole || !pdf.drawn_whole(index) {
                        return Ok(None);
                    }
                    // Pixels of the picture for each pixel of the drawing.
                    drawn.fine = (placed.fine / scale).min(1.0);
                    drawn.cover = pdf.cover(index, &placed, scale);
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
    // An animated picture can start with a frame that covers part of it.
    if (info.width as usize, info.height as usize) != (w, h) {
        return Err(Error::Unreadable("the PNG picture"));
    }
    let n = info.color_type.samples();
    let alpha = n == 2 || n == 4;
    // What shows through is not paper that was seen.
    if alpha
        && buf[..info.buffer_size()]
            .chunks_exact(n)
            .any(|c| c[n - 1] < 255)
    {
        return Err(Error::Unreadable(
            "a PNG picture with see-through parts (save it as JPEG)",
        ));
    }
    let px = buf[..info.buffer_size()]
        .chunks_exact(n)
        .flat_map(|c| if n < 3 { [c[0]; 3] } else { [c[0], c[1], c[2]] })
        .collect();
    Ok(Rgb {
        w,
        h,
        px,
        shrunk: 1,
        fine: 1.0,
        cover: None,
    })
}

fn jpeg(data: &[u8], limits: &Limits) -> Result<Rgb, Error> {
    use zune_jpeg::zune_core::{
        bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions,
    };
    let bad = |_| Error::Unreadable("the JPEG picture");
    let options = DecoderOptions::default()
        .jpeg_set_out_colorspace(ColorSpace::RGB)
        // A file that is cut short or broken is not filled in with grey.
        .set_strict_mode(true)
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
        cover: None,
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
        cover: p.cover.map(|c| c.map(|v| v / k as f64)),
    }
}
