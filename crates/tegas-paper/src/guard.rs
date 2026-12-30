//! What is checked in a PDF before hayro reads it. hayro has no bounds of its
//! own: it expands the whole page tree, inflates streams without end and makes
//! room for every declared pixel of a picture. So every object of the file is
//! read here first. What cannot be followed is refused.

use std::collections::{HashMap, HashSet};
use std::io::Read;

use hayro::hayro_syntax::object::{Array, Dict, FromBytes, MaybeRef, Name, Object};
use hayro::hayro_syntax::reader::{Reader, ReaderExt};

use crate::{Error, Limits};

/// All decoded streams of a file together, in parts of the byte limit: a scan
/// of 100 pages of pictures stored flat is under it.
const DECODED: usize = 20;
/// Deeper page trees than this are refused; real ones are a few levels.
const DEPTH: usize = 64;
/// The longest side of a picture.
const SIDE: u64 = 30_000;

type Id = (i32, i32);

/// What an [`Error::Unreadable`] names for an encrypted PDF.
pub const ENCRYPTED_PDF: &str = "an encrypted PDF";
/// The same for a filter that is not read.
pub const UNREAD_FILTER: &str = "a PDF with a filter that is not read, such as JBIG2 or LZW";

/// The bytes after an object number that could be its definition.
#[derive(Default)]
struct Objects<'a> {
    bodies: HashMap<Id, Vec<&'a [u8]>>,
}

fn space(b: u8) -> bool {
    matches!(b, 0 | 9 | 10 | 12 | 13 | 32)
}

/// Skips white space and comments. `budget` bounds the work spent in comments,
/// which would else be read again from each number before them.
fn skip(data: &[u8], mut at: usize, budget: &mut usize) -> Option<usize> {
    loop {
        match data.get(at) {
            Some(&b) if space(b) => at += 1,
            Some(b'%') => {
                while data.get(at).is_some_and(|&b| b != b'\n' && b != b'\r') {
                    at += 1;
                    *budget = budget.checked_sub(1)?;
                }
            }
            _ => return Some(at),
        }
    }
}

fn number(data: &[u8], at: usize) -> Option<(i32, usize)> {
    let n = data[at..]
        .iter()
        .take(11)
        .take_while(|b| b.is_ascii_digit())
        .count();
    let value = std::str::from_utf8(&data[at..at + n]).ok()?.parse().ok()?;
    Some((value, at + n))
}

/// Every `N G obj` in the file, with where its body starts.
fn headers(data: &[u8]) -> Option<Vec<(Id, usize)>> {
    let mut budget = 2 * data.len() + (1 << 20);
    let mut out = Vec::new();
    for start in 0..data.len() {
        if !data[start].is_ascii_digit() || (start > 0 && data[start - 1].is_ascii_digit()) {
            continue;
        }
        let Some((object, at)) = number(data, start) else {
            continue;
        };
        let at = skip(data, at, &mut budget)?;
        let Some((generation, at)) = data.get(at).and_then(|_| number(data, at)) else {
            continue;
        };
        let at = skip(data, at, &mut budget)?;
        if data[at..].starts_with(b"obj") {
            out.push(((object, generation), skip(data, at + 3, &mut budget)?));
        }
    }
    Some(out)
}

fn name(dict: &Dict<'_>, long: &str, short: &str) -> Vec<u8> {
    dict.get::<Name<'_>>(long)
        .or_else(|| dict.get::<Name<'_>>(short))
        .map_or_else(Vec::new, |n| n.to_vec())
}

impl<'a> Objects<'a> {
    fn dicts(&self, id: Id) -> impl Iterator<Item = Dict<'a>> + '_ {
        self.bodies
            .get(&id)
            .into_iter()
            .flatten()
            .filter_map(|b| Dict::from_bytes(b))
    }

    /// A number of a dictionary, direct or behind a reference; the largest of
    /// all definitions. `Err` when it is there and cannot be followed.
    fn number(&self, dict: &Dict<'a>, keys: [&str; 2], absent: u64) -> Result<u64, ()> {
        let found = dict
            .get_raw::<Object<'a>>(keys[0])
            .or_else(|| dict.get_raw::<Object<'a>>(keys[1]));
        let plain = |o: Object<'_>| match o {
            Object::Number(n) => u64::try_from(n.as_i64()).map_err(|_| ()),
            _ => Err(()),
        };
        match found {
            None => Ok(absent),
            Some(MaybeRef::NotRef(o)) => plain(o),
            Some(MaybeRef::Ref(r)) => self
                .bodies
                .get(&(r.obj_number, r.gen_number))
                .into_iter()
                .flatten()
                .map(|b| Object::from_bytes(b).ok_or(()).and_then(plain))
                .try_fold(None, |most: Option<u64>, v| v.map(|v| most.max(Some(v))))?
                .ok_or(()),
        }
    }
}

struct Check {
    limits: Limits,
    /// What is left of the bytes that streams may decode to.
    left: usize,
    name: &'static str,
}

/// The dictionary of a body and, for a stream, everything from its first byte.
fn split(body: &[u8]) -> Option<(Dict<'_>, Option<&[u8]>)> {
    let mut reader = Reader::new(body);
    let dict = reader.read_without_context::<Dict<'_>>()?;
    let mut rest = &body[reader.offset().min(body.len())..];
    while rest.first().is_some_and(|&b| space(b)) {
        rest = &rest[1..];
    }
    let data = rest.strip_prefix(b"stream").map(|d| {
        let d = d.strip_prefix(b"\r").unwrap_or(d);
        d.strip_prefix(b"\n").unwrap_or(d)
    });
    Some((dict, data))
}

fn ascii85(data: &[u8], most: usize) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let (mut group, mut n) = (0u64, 0);
    for &b in data {
        match b {
            b'~' => break,
            b'z' if n == 0 => out.extend([0; 4]),
            b'!'..=b'u' => {
                group = group * 85 + (b - b'!') as u64;
                n += 1;
                if n == 5 {
                    out.extend((group as u32).to_be_bytes());
                    (group, n) = (0, 0);
                }
            }
            b if space(b) => {}
            _ => return None,
        }
        if out.len() > most {
            return None;
        }
    }
    if n > 1 {
        for _ in n..5 {
            group = group * 85 + 84;
        }
        out.extend(&(group as u32).to_be_bytes()[..n - 1]);
    }
    Some(out)
}

/// Inflates until the stream ends, and no further than `most`. Gives the length,
/// and the bytes when `keep` is set.
fn inflate(data: &[u8], most: usize, keep: bool) -> Option<(usize, Vec<u8>)> {
    let run = |reader: &mut dyn Read| {
        let (mut out, mut total, mut part) = (Vec::new(), 0, [0u8; 1 << 16]);
        loop {
            match reader.read(&mut part) {
                Ok(0) => return (true, Some((total, out))),
                Ok(n) => {
                    total += n;
                    if total > most {
                        return (true, None);
                    }
                    if keep {
                        out.extend(&part[..n]);
                    }
                }
                // hayro tries the bytes without a zlib header then.
                Err(_) => return (false, Some((total, out))),
            }
        }
    };
    let (whole, found) = run(&mut flate2::read::ZlibDecoder::new(data));
    if whole {
        return found;
    }
    run(&mut flate2::read::DeflateDecoder::new(data)).1
}

/// Width and height of the frame of a JPEG.
fn jpeg_size(data: &[u8]) -> Option<(u64, u64)> {
    let mut at = 2;
    loop {
        let [0xff, marker] = *data.get(at..at + 2)? else {
            at += 1;
            continue;
        };
        match marker {
            0xff => at += 1,
            0xc0..=0xcf if ![0xc4, 0xc8, 0xcc].contains(&marker) => {
                let d = data.get(at + 5..at + 9)?;
                let pair = |i: usize| u64::from(u16::from_be_bytes([d[i], d[i + 1]]));
                return Some((pair(2), pair(0)));
            }
            0x01 | 0xd0..=0xd8 => at += 2,
            0xd9 | 0xda => return None,
            _ => {
                let d = data.get(at + 2..at + 4)?;
                at += 2 + usize::from(u16::from_be_bytes([d[0], d[1]]));
            }
        }
    }
}

/// Width and height of a JPEG 2000 picture of at most four parts.
fn jpx_size(data: &[u8]) -> Option<(u64, u64)> {
    let start = data
        .windows(4)
        .take(1 << 16)
        .position(|w| w == [0xff, 0x4f, 0xff, 0x51])?;
    let d = data.get(start + 8..start + 42)?;
    let word = |i: usize| u64::from(u32::from_be_bytes([d[i], d[i + 1], d[i + 2], d[i + 3]]));
    (u16::from_be_bytes([d[32], d[33]]) <= 4).then(|| (word(0), word(4)))
}

impl Check {
    fn unreadable(&self) -> Error {
        Error::Unreadable(self.name)
    }

    fn picture(&self, w: u64, h: u64) -> Result<(), Error> {
        let fits = w <= SIDE && h <= SIDE && w * h <= self.limits.max_pixels;
        fits.then_some(()).ok_or(Error::TooLarge(self.name))
    }

    fn take(&mut self, n: usize) -> Result<(), Error> {
        self.left = self.left.checked_sub(n).ok_or(Error::TooLarge(self.name))?;
        Ok(())
    }

    /// Decodes one stream within the limits; the bytes of an object stream are
    /// kept.
    fn stream<'a>(
        &mut self,
        objects: &Objects<'a>,
        dict: &Dict<'a>,
        data: &[u8],
    ) -> Result<Option<Vec<u8>>, Error> {
        let bad = self.unreadable();
        let kind = name(dict, "Type", "Type");
        let keep = kind == b"ObjStm";
        let number = |keys, absent| {
            objects
                .number(dict, keys, absent)
                .map_err(|()| Error::Unreadable(self.name))
        };
        // The `W` of a cross-reference stream is the widths of its fields, not
        // the width of a picture.
        let fields = kind == b"XRef" && dict.get::<Array<'_>>("W").is_some();
        let short = if fields { "Width" } else { "W" };
        let width = number(["Width", short], 0)?;
        let height = number(["Height", "H"], 0)?;
        if name(dict, "Subtype", "Subtype") == b"Image" {
            self.picture(width, height)?;
            let many = dict
                .get::<Array<'_>>("ColorSpace")
                .and_then(|a| a.iter::<Name<'_>>().next())
                .is_some_and(|n| &*n == b"DeviceN");
            let referred = matches!(
                dict.get_raw::<Object<'_>>("ColorSpace"),
                Some(MaybeRef::Ref(r)) if objects.bodies.get(&(r.obj_number, r.gen_number))
                    .into_iter().flatten().any(|b| b.windows(7).take(40).any(|w| w == b"DeviceN"))
            );
            if many || referred {
                return Err(bad);
            }
        }
        let value = dict
            .get_raw::<Object<'_>>("F")
            .or_else(|| dict.get_raw::<Object<'_>>("Filter"));
        let filters: Vec<Vec<u8>> = match value {
            None => Vec::new(),
            Some(MaybeRef::NotRef(Object::Name(n))) => vec![n.to_vec()],
            Some(MaybeRef::NotRef(Object::Array(a))) => {
                let names: Vec<_> = a.iter::<Name<'_>>().map(|n| n.to_vec()).collect();
                if names.len() != a.raw_iter().count() || names.len() > 3 {
                    return Err(bad);
                }
                names
            }
            _ => return Err(bad),
        };
        let params = dict
            .get::<Dict<'_>>("DecodeParms")
            .or_else(|| dict.get::<Dict<'_>>("DP"))
            .or_else(|| {
                dict.get::<Array<'_>>("DecodeParms")
                    .or_else(|| dict.get::<Array<'_>>("DP"))
                    .and_then(|a| a.iter::<Dict<'_>>().last())
            })
            .unwrap_or_default();
        let param = |key, absent| {
            objects
                .number(&params, [key, key], absent)
                .map_err(|()| Error::Unreadable(self.name))
        };
        let columns = param("Columns", 1)?;
        let colours = param("Colors", 1)?;
        let rows = param("Rows", 0)?;
        let fax_columns = param("Columns", 1728)?;
        let most = usize::try_from(self.limits.max_pixels.saturating_mul(4))
            .unwrap_or(usize::MAX)
            .min(self.left);
        let mut held: Option<Vec<u8>> = None;
        let mut inflated = false;
        for (i, filter) in filters.iter().enumerate() {
            let last = i + 1 == filters.len();
            let input = held.as_deref().unwrap_or(data);
            match filter.as_slice() {
                b"ASCII85Decode" | b"A85" if !inflated => {
                    let out = ascii85(input, most).ok_or(Error::Unreadable(self.name))?;
                    self.take(out.len())?;
                    held = Some(out);
                }
                b"FlateDecode" | b"Fl" if !inflated => {
                    if columns.saturating_mul(colours) > 1 << 20 {
                        return Err(Error::TooLarge(self.name));
                    }
                    let (n, out) =
                        inflate(input, most, keep || !last).ok_or(Error::TooLarge(self.name))?;
                    self.take(n)?;
                    held = Some(out);
                    inflated = true;
                }
                b"DCTDecode" | b"DCT" if last => {
                    let (w, h) = jpeg_size(input).ok_or(Error::Unreadable(self.name))?;
                    self.picture(w, h)?;
                }
                b"JPXDecode" if last => {
                    let (w, h) = jpx_size(input).ok_or(Error::Unreadable(self.name))?;
                    self.picture(w, h)?;
                }
                b"CCITTFaxDecode" | b"CCF" if last => {
                    self.picture(fax_columns, rows.max(height))?;
                }
                _ => return Err(Error::Unreadable(UNREAD_FILTER)),
            }
        }
        // An object stream that is not inflated is stored as it is.
        Ok(keep.then(|| held.unwrap_or_else(|| data.to_vec())))
    }

    /// The pages and nodes below a page tree node, as hayro expands it.
    fn count(
        &self,
        objects: &Objects<'_>,
        node: &Dict<'_>,
        seen: &mut HashMap<Id, u64>,
        open: &mut HashSet<Id>,
        depth: usize,
    ) -> Result<u64, Error> {
        let most = 4 * self.limits.max_pages as u64 + 64;
        if depth > DEPTH {
            return Err(self.unreadable());
        }
        let kids = match node.get_raw::<Array<'_>>("Kids") {
            None => return Ok(1),
            Some(MaybeRef::NotRef(a)) => vec![a],
            Some(MaybeRef::Ref(r)) => objects
                .bodies
                .get(&(r.obj_number, r.gen_number))
                .into_iter()
                .flatten()
                .filter_map(|b| Array::from_bytes(b))
                .collect(),
        };
        let pages = |d: &Dict<'_>| name(d, "Type", "Type") == b"Pages";
        let mut worst = 1u64;
        for array in kids {
            let mut total = 1u64;
            let mut twice = HashSet::new();
            for kid in array.raw_iter() {
                total += match kid {
                    MaybeRef::Ref(r) => {
                        let id = (r.obj_number, r.gen_number);
                        if !twice.insert(id) || !objects.bodies.contains_key(&id) {
                            return Err(self.unreadable());
                        }
                        if let Some(&n) = seen.get(&id) {
                            n
                        } else {
                            if !open.insert(id) {
                                return Err(self.unreadable());
                            }
                            let mut n = 1;
                            for dict in objects.dicts(id).filter(|d| pages(d)) {
                                n = n.max(self.count(objects, &dict, seen, open, depth + 1)?);
                            }
                            open.remove(&id);
                            seen.insert(id, n);
                            n
                        }
                    }
                    MaybeRef::NotRef(Object::Dict(d)) if pages(&d) => {
                        self.count(objects, &d, seen, open, depth + 1)?
                    }
                    MaybeRef::NotRef(_) => 1,
                };
                if total > most {
                    return Err(Error::TooLarge(self.name));
                }
            }
            worst = worst.max(total);
        }
        Ok(worst)
    }
}

/// Refuses a PDF that would take more than the limits allow to read.
pub fn check(data: &[u8], limits: &Limits, label: &'static str) -> Result<(), Error> {
    let mut check = Check {
        limits: *limits,
        left: limits.max_bytes.saturating_mul(DECODED),
        name: label,
    };
    let encrypted = data
        .windows(9)
        .any(|w| w.starts_with(b"/Encrypt") && !w[8].is_ascii_alphabetic());
    if encrypted {
        return Err(Error::Unreadable(ENCRYPTED_PDF));
    }
    let found = headers(data).ok_or(check.unreadable())?;
    let mut objects = Objects::default();
    for &(id, at) in &found {
        objects.bodies.entry(id).or_default().push(&data[at..]);
    }
    let mut packed = Vec::new();
    for &(_, at) in &found {
        let Some((dict, Some(stream))) = split(&data[at..]) else {
            continue;
        };
        if let Some(out) = check.stream(&objects, &dict, stream)? {
            let n = objects.number(&dict, ["N", "N"], 0);
            let first = objects.number(&dict, ["First", "First"], 0);
            let (Ok(n), Ok(first)) = (n, first) else {
                return Err(check.unreadable());
            };
            packed.push((out, n, first as usize));
        }
    }
    // The objects inside object streams.
    for (out, n, first) in &packed {
        let mut at = 0;
        let mut budget = out.len();
        for _ in 0..(*n).min(out.len() as u64) {
            let mut next = || {
                at = skip(out, at, &mut budget)?;
                let (v, after) = out.get(at).and_then(|_| number(out, at))?;
                at = after;
                Some(v)
            };
            let (Some(object), Some(offset)) = (next(), next()) else {
                break;
            };
            if let Some(body) = out.get(first.saturating_add(offset as usize)..) {
                objects.bodies.entry((object, 0)).or_default().push(body);
            }
        }
    }
    let (mut seen, mut open) = (HashMap::new(), HashSet::new());
    let bodies = objects.bodies.values().flatten();
    for body in bodies {
        let Some(dict) = Dict::from_bytes(body) else {
            continue;
        };
        if name(&dict, "Type", "Type") == b"Pages" {
            check.count(&objects, &dict, &mut seen, &mut open, 0)?;
        }
        // The root of the tree, which need not say what it is.
        match dict.get_raw::<Object<'_>>("Pages") {
            Some(MaybeRef::Ref(r)) => {
                for root in objects.dicts((r.obj_number, r.gen_number)) {
                    check.count(&objects, &root, &mut seen, &mut open, 0)?;
                }
            }
            Some(MaybeRef::NotRef(Object::Dict(root))) => {
                check.count(&objects, &root, &mut seen, &mut open, 0)?;
            }
            _ => {}
        }
    }
    Ok(())
}
