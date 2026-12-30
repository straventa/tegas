//! What is checked in a PDF before hayro reads it. hayro has no bounds of its
//! own: it expands the whole page tree, inflates streams without end and makes
//! room for every declared pixel of a picture. So every object of the file is
//! read here first. What cannot be followed is refused.

use std::cell::Cell;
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
/// Deeper nesting of `[` and `<<` than this is refused: hayro calls itself for
/// each level and would overflow the stack.
const NESTING: usize = 100;
/// Definitions of one object number, and places in a content stream from which
/// reading may resume after inline images.
const DEFINITIONS: usize = 64;
/// The keys that have a long and a short form. Readers differ in which one they
/// take.
const PAIRS: [(&str, &str); 6] = [
    ("Width", "W"),
    ("Height", "H"),
    ("Filter", "F"),
    ("DecodeParms", "DP"),
    ("ColorSpace", "CS"),
    ("BitsPerComponent", "BPC"),
];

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

fn numeric(b: u8) -> bool {
    b.is_ascii_digit() || matches!(b, b'+' | b'-' | b'.')
}

/// The run of digits, signs and dots at `at`.
fn word(data: &[u8], at: usize) -> &[u8] {
    let n = data[at..].iter().take_while(|&&b| numeric(b)).count();
    &data[at..at + n]
}

/// A whole number of at most ten digits.
fn number(data: &[u8], at: usize) -> Option<(i32, usize)> {
    let digits = word(data, at);
    if digits.len() > 10 || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let value = std::str::from_utf8(digits).ok()?.parse().ok()?;
    Some((value, at + digits.len()))
}

/// Every `N G obj` in the file, with where its body starts. `None` for a header
/// that hayro could read and this cannot, such as one with a very long or a real
/// number.
fn headers(data: &[u8]) -> Option<Vec<(Id, usize)>> {
    let mut budget = 2 * data.len() + (1 << 20);
    let mut out = Vec::new();
    for start in 0..data.len() {
        if !numeric(data[start]) || (start > 0 && numeric(data[start - 1])) {
            continue;
        }
        let second = skip(data, start + word(data, start).len(), &mut budget)?;
        if second >= data.len() || word(data, second).is_empty() {
            continue;
        }
        let keyword = skip(data, second + word(data, second).len(), &mut budget)?;
        if !data[keyword..].starts_with(b"obj") {
            continue;
        }
        let (object, _) = number(data, start)?;
        let (generation, _) = number(data, second)?;
        out.push(((object, generation), skip(data, keyword + 3, &mut budget)?));
    }
    Some(out)
}

/// Why PDF syntax is refused.
#[derive(Debug)]
pub enum Why {
    /// Nested too deep, too much work, or an inline image that cannot be read.
    Broken,
    /// An inline image with a filter.
    Filtered,
    /// An inline image over the bounds.
    Large,
}

impl Why {
    pub fn error(self, name: &'static str) -> Error {
        match self {
            Why::Broken => Error::Unreadable(name),
            Why::Filtered => Error::Unreadable(UNREAD_FILTER),
            Why::Large => Error::TooLarge(name),
        }
    }
}

fn delimiter(b: u8) -> bool {
    matches!(
        b,
        b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
    )
}

/// The end of the token that starts at `at`, which is not white space.
fn token(data: &[u8], at: usize) -> usize {
    let run = |from: usize| {
        from + data[from..]
            .iter()
            .take_while(|&&b| !space(b) && !delimiter(b))
            .count()
    };
    match data[at] {
        b'%' => {
            at + data[at..]
                .iter()
                .take_while(|&&b| b != b'\n' && b != b'\r')
                .count()
        }
        b'(' => {
            let (mut i, mut open) = (at, 0usize);
            while i < data.len() {
                match data[i] {
                    b'\\' => i += 1,
                    b'(' => open += 1,
                    b')' => {
                        open -= 1;
                        if open == 0 {
                            return i + 1;
                        }
                    }
                    _ => {}
                }
                i += 1;
            }
            data.len()
        }
        b'<' | b'>' if data.get(at + 1) == Some(&data[at]) => at + 2,
        b'<' => data[at..]
            .iter()
            .position(|&b| b == b'>')
            .map_or(data.len(), |n| at + n + 1),
        b'/' => run(at + 1),
        b if delimiter(b) => at + 1,
        _ => run(at),
    }
}

/// The next token that is not a comment.
fn next_token<'a>(data: &'a [u8], at: &mut usize) -> Option<&'a [u8]> {
    loop {
        while *at < data.len() && space(data[*at]) {
            *at += 1;
        }
        if *at >= data.len() {
            return None;
        }
        let start = *at;
        *at = token(data, start);
        if data[start] != b'%' {
            return Some(&data[start..*at]);
        }
    }
}

/// Reads the dictionary of an inline image, after `BI`, up to `ID`: it must be
/// plain, without a filter and within the bounds.
fn inline_image(data: &[u8], at: &mut usize, limits: &Limits) -> Result<(), Why> {
    let value = |t: &[u8]| {
        t.starts_with(b"/")
            || (t.starts_with(b"<") && t != b"<<")
            || matches!(t, b"true" | b"false" | b"null")
            || t.first().is_some_and(|&b| numeric(b))
    };
    let (mut width, mut height) = (None, None);
    loop {
        let key = next_token(data, at).ok_or(Why::Broken)?;
        if key == b"ID" {
            break;
        }
        let key = Name::from_bytes(key).ok_or(Why::Broken)?;
        if matches!(&*key, b"F" | b"Filter") {
            return Err(Why::Filtered);
        }
        let first = next_token(data, at).ok_or(Why::Broken)?;
        if first == b"[" {
            loop {
                match next_token(data, at).ok_or(Why::Broken)? {
                    b"]" => break,
                    t if value(t) && Name::from_bytes(t).is_none_or(|n| &*n != b"DeviceN") => {}
                    _ => return Err(Why::Broken),
                }
            }
        } else if !value(first) {
            return Err(Why::Broken);
        }
        let side = match &*key {
            b"W" | b"Width" => &mut width,
            b"H" | b"Height" => &mut height,
            _ => continue,
        };
        let n = std::str::from_utf8(first)
            .ok()
            .and_then(|t| t.parse::<u64>().ok())
            .ok_or(Why::Broken)?;
        if side.replace(n).is_some() {
            return Err(Why::Broken);
        }
    }
    let (Some(w), Some(h)) = (width, height) else {
        return Err(Why::Broken);
    };
    let fits = w <= SIDE && h <= SIDE && w * h <= limits.max_pixels;
    fits.then_some(()).ok_or(Why::Large)
}

/// Reads one object at `from`, or with `limits` a whole content stream, without
/// building anything, and refuses deep nesting. In a content stream it stops
/// after the dictionary of an inline image and gives that place.
fn walk(
    data: &[u8],
    from: usize,
    limits: Option<&Limits>,
    budget: &mut usize,
) -> Result<Option<usize>, Why> {
    let (mut at, mut depth) = (from, 0usize);
    loop {
        let before = at;
        let Some(t) = next_token(data, &mut at) else {
            return Ok(None);
        };
        *budget = budget.checked_sub(at - before).ok_or(Why::Broken)?;
        match t {
            b"[" | b"<<" => {
                depth += 1;
                if depth > NESTING {
                    return Err(Why::Broken);
                }
            }
            b"]" | b">>" => depth = depth.saturating_sub(1),
            b"BI" => {
                if let Some(limits) = limits {
                    inline_image(data, &mut at, limits)?;
                    return Ok(Some(at));
                }
            }
            _ => {}
        }
        if limits.is_none() && depth == 0 {
            return Ok(None);
        }
    }
}

/// The bounds on a content stream: its nesting, and its inline images. Where the
/// data of an inline image ends is a guess of each reader, so what follows is
/// checked from every place where it could end.
pub fn content(data: &[u8], limits: &Limits) -> Result<(), Why> {
    let mut starts = vec![0];
    let mut seen = 0;
    let mut i = 0;
    while i < starts.len() {
        let mut budget = usize::MAX;
        if let Some(id) = walk(data, starts[i], Some(limits), &mut budget)? {
            let from = id.max(seen);
            for (n, two) in data.get(from..).unwrap_or_default().windows(2).enumerate() {
                if two == b"EI" {
                    starts.push(from + n + 2);
                    if starts.len() > DEFINITIONS {
                        return Err(Why::Broken);
                    }
                }
            }
            // Those before were added for an earlier image.
            seen = data.len();
        }
        i += 1;
    }
    Ok(())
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
                .map(|b| {
                    let is_number = b.first().is_some_and(|&b| numeric(b));
                    let value = is_number.then(|| Object::from_bytes(b)).flatten();
                    value.ok_or(()).and_then(plain)
                })
                .try_fold(None, |most: Option<u64>, v| v.map(|v| most.max(Some(v))))?
                .ok_or(()),
        }
    }
}

struct Check {
    limits: Limits,
    /// What is left of the bytes that streams may decode to.
    left: usize,
    /// What is left of the bytes that may be parsed, so that many headers or
    /// references to one large object cannot take hours.
    work: Cell<usize>,
    name: &'static str,
}

/// Whether an object is, or holds however deep, the name `DeviceN`: a colour
/// space of that kind makes hayro make room for every one of its colours. An
/// object that is the bare name is refused too, so that no reference needs to be
/// followed, and it does not matter which number hayro gives it.
fn device_n(value: &Object<'_>) -> bool {
    let inside = |v: MaybeRef<Object<'_>>| matches!(v, MaybeRef::NotRef(o) if device_n(&o));
    match value {
        Object::Name(n) => &**n == b"DeviceN",
        Object::Array(a) => a.raw_iter().any(inside),
        Object::Dict(d) => d.entries().any(|(_, v)| inside(v)),
        Object::Stream(s) => s.dict().entries().any(|(_, v)| inside(v)),
        _ => false,
    }
}

/// Where each object of an object stream starts and ends. The header is read
/// strictly, not guessed at as hayro does: it holds exactly `n` pairs of a
/// number and an offset, no number twice, and offsets that start at 0, rise and
/// stay inside.
fn places(out: &[u8], n: usize, first: usize) -> Option<Vec<(i32, usize, usize)>> {
    let header = out.get(..first)?;
    // Without this, the last offset runs into a number that is the first object.
    let apart = n == 0
        || header.last().is_some_and(|&b| space(b))
        || matches!(out.get(first), Some(b'<' | b'[' | b'(' | b'/'));
    let mut words = header.split(|&b| space(b)).filter(|w| !w.is_empty());
    let mut next = || {
        let word = words.next()?;
        let (value, len) = number(word, 0)?;
        (len == word.len()).then_some(value)
    };
    let (mut found, mut twice) = (Vec::<(i32, usize, usize)>::new(), HashSet::new());
    for _ in 0..n {
        let (object, offset) = (next()?, usize::try_from(next()?).ok()?);
        let start = first.checked_add(offset)?;
        let rises = match found.last_mut() {
            None => offset == 0,
            Some(before) => {
                before.2 = start;
                start > before.1
            }
        };
        if !rises || start >= out.len() || !twice.insert(object) {
            return None;
        }
        found.push((object, start, out.len()));
    }
    (apart && words.next().is_none()).then_some(found)
}

/// The one object between `start` and `end`, with nothing but white space around
/// it, read as hayro reads it: from there on, however far it goes.
fn one_object(out: &[u8], mut start: usize, end: usize) -> Option<&[u8]> {
    while start < end && space(out[start]) {
        start += 1;
    }
    let body = out.get(start..)?;
    if body.first() == Some(&b'%') {
        return None;
    }
    let mut reader = Reader::new(body);
    // hayro would read a stream here, which is not checked.
    if matches!(
        reader.read_without_context::<Object<'_>>()?,
        Object::Stream(_)
    ) {
        return None;
    }
    let rest = body.get(reader.offset()..end - start)?;
    rest.iter().all(|&b| space(b)).then_some(body)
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
/// and the bytes when `keep` is set. A stream that neither decoder takes to its
/// end is refused: hayro has a third, lenient one, which is not bounded.
fn inflate(data: &[u8], most: usize, keep: bool) -> Result<(usize, Vec<u8>), Why> {
    let run = |reader: &mut dyn Read| {
        let (mut out, mut total, mut part) = (Vec::new(), 0, [0u8; 1 << 16]);
        loop {
            match reader.read(&mut part) {
                Ok(0) => return Ok((total, out)),
                Ok(n) => {
                    total += n;
                    if total > most {
                        return Err(Why::Large);
                    }
                    if keep {
                        out.extend(&part[..n]);
                    }
                }
                Err(_) => return Err(Why::Broken),
            }
        }
    };
    if data.is_empty() {
        return Ok((0, Vec::new()));
    }
    // hayro tries the bytes without a zlib header when the first fails.
    match run(&mut flate2::read::ZlibDecoder::new(data)) {
        Err(Why::Broken) => run(&mut flate2::read::DeflateDecoder::new(data)),
        found => found,
    }
}

/// Width and height of the frame of a JPEG.
pub fn jpeg_size(data: &[u8]) -> Option<(u64, u64)> {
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
                // A frame of no rows would make a decoder take gigabytes.
                return Some((pair(2), pair(0))).filter(|&(w, h)| w > 0 && h > 0);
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

    fn work(&self, n: usize) -> Result<(), Error> {
        let left = self.work.get().checked_sub(n).ok_or(self.unreadable())?;
        self.work.set(left);
        Ok(())
    }

    /// What no dictionary may say.
    fn keys(&self, dict: &Dict<'_>) -> Result<(), Error> {
        if dict.contains_key("Encrypt") {
            return Err(Error::Unreadable(ENCRYPTED_PDF));
        }
        let twice = PAIRS
            .iter()
            .any(|(long, short)| dict.contains_key(long) && dict.contains_key(short));
        (!twice).then_some(()).ok_or(self.unreadable())
    }

    /// The bytes of a stream as hayro takes them: by /Length when `endstream`
    /// follows there, else up to the first `endstream`.
    fn extent<'d>(
        &self,
        objects: &Objects<'_>,
        dict: &Dict<'_>,
        data: &'d [u8],
    ) -> Result<&'d [u8], Error> {
        let ends = |at: usize| {
            data.get(at..).is_some_and(|rest| {
                let n = rest.iter().take(32).take_while(|&&b| space(b)).count();
                rest[n..].starts_with(b"endstream")
            })
        };
        // A length that cannot be followed makes hayro search too.
        let length = Some(())
            .and_then(|()| {
                let n = match dict.get_raw::<Object<'_>>("Length")? {
                    MaybeRef::NotRef(Object::Number(n)) => u64::try_from(n.as_i64()).ok(),
                    MaybeRef::Ref(r) => objects
                        .bodies
                        .get(&(r.obj_number, r.gen_number))
                        .and_then(|b| number(b.last()?, 0))
                        .and_then(|(n, _)| u64::try_from(n).ok()),
                    _ => None,
                }?;
                usize::try_from(n).ok()
            })
            .filter(|&n| ends(n));
        if let Some(n) = length {
            return Ok(&data[..n]);
        }
        let n = data.windows(9).position(|w| w == b"endstream");
        let n = n.unwrap_or(data.len());
        self.work(n)?;
        Ok(&data[..n])
    }

    /// Every dictionary of decode parameters of a stream: of one filter, or of
    /// each filter of an array.
    fn params<'a>(&self, objects: &Objects<'a>, dict: &Dict<'a>) -> Result<Vec<Dict<'a>>, Error> {
        fn add<'a>(
            check: &Check,
            objects: &Objects<'a>,
            value: MaybeRef<Object<'a>>,
            out: &mut Vec<Dict<'a>>,
            depth: usize,
        ) -> Result<(), Error> {
            match value {
                MaybeRef::NotRef(Object::Null(_)) => {}
                MaybeRef::NotRef(Object::Dict(d)) => {
                    check.keys(&d)?;
                    out.push(d);
                }
                MaybeRef::NotRef(Object::Array(a)) if depth == 0 => {
                    for item in a.raw_iter().take(4) {
                        add(check, objects, item, out, 1)?;
                    }
                    if a.raw_iter().count() > 3 {
                        return Err(check.unreadable());
                    }
                }
                MaybeRef::Ref(r) => {
                    let bodies = objects.bodies.get(&(r.obj_number, r.gen_number));
                    for body in bodies.ok_or(check.unreadable())? {
                        let value = Object::from_bytes(body).ok_or(check.unreadable())?;
                        if let Object::Dict(d) = &value {
                            check.work(d.data().len())?;
                        }
                        if let Object::Array(a) = &value {
                            check.work(a.data().len())?;
                        }
                        add(check, objects, MaybeRef::NotRef(value), out, depth)?;
                    }
                }
                _ => return Err(check.unreadable()),
            }
            Ok(())
        }
        let mut out = Vec::new();
        let value = dict
            .get_raw::<Object<'a>>("DecodeParms")
            .or_else(|| dict.get_raw::<Object<'a>>("DP"));
        if let Some(value) = value {
            add(self, objects, value, &mut out, 0)?;
        }
        Ok(out)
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
        // A file of its own.
        if dict.contains_key("F") {
            return Err(bad);
        }
        let data = self.extent(objects, dict, data)?;
        let kind = name(dict, "Type", "Type");
        // hayro reads the objects of a stream whatever its type says.
        let objects_in =
            kind == b"ObjStm" || (dict.contains_key("N") && dict.contains_key("First"));
        let subtype = name(dict, "Subtype", "Subtype");
        let picture_like =
            subtype == b"Image" || (dict.contains_key("Width") || dict.contains_key("W"));
        // Streams that may hold operators: not pictures, fonts, colour
        // profiles, attached files or metadata, whose bytes can look like
        // anything. What a page or a form draws is checked again where it is
        // drawn.
        let operators = !objects_in
            && !picture_like
            && !matches!(
                subtype.as_slice(),
                b"Type1C" | b"CIDFontType0C" | b"OpenType"
            )
            && !subtype.contains(&b'/')
            && !matches!(kind.as_slice(), b"XRef" | b"EmbeddedFile" | b"Metadata")
            && !dict.contains_key("Length1")
            && !(dict.contains_key("N") && kind.is_empty());
        let keep = objects_in || operators;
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
        }
        let value = dict.get_raw::<Object<'_>>("Filter");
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
        let params = self.params(objects, dict)?;
        // The largest value of one parameter in all of them.
        let param = |key, absent| {
            let mut most = None;
            for d in &params {
                let v = objects
                    .number(d, [key, key], absent)
                    .map_err(|()| Error::Unreadable(self.name))?;
                most = most.max(Some(v));
            }
            Ok::<_, Error>(most.unwrap_or(absent))
        };
        let columns = param("Columns", 1)?;
        let colours = param("Colors", 1)?;
        let fax_columns = param("Columns", 1728)?;
        let fax_rows = param("Rows", height)?;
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
                        inflate(input, most, keep || !last).map_err(|w| w.error(self.name))?;
                    self.take(n)?;
                    held = Some(out);
                    inflated = true;
                }
                b"DCTDecode" | b"DCT" if last && picture_like && !objects_in => {
                    let (w, h) = jpeg_size(input).ok_or(Error::Unreadable(self.name))?;
                    self.picture(w, h)?;
                    return Ok(None);
                }
                b"CCITTFaxDecode" | b"CCF" if last && picture_like && !objects_in => {
                    // Without a number of rows, hayro decodes to the end of
                    // the data.
                    if fax_rows == 0 {
                        return Err(bad);
                    }
                    self.picture(fax_columns, fax_rows.max(height))?;
                    return Ok(None);
                }
                _ => return Err(Error::Unreadable(UNREAD_FILTER)),
            }
        }
        let decoded = held.as_deref().unwrap_or(data);
        if operators {
            content(decoded, &self.limits).map_err(|w| w.error(self.name))?;
        }
        // An object stream that is not inflated is stored as it is.
        Ok(objects_in.then(|| held.unwrap_or_else(|| data.to_vec())))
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
        for array in &kids {
            self.work(array.data().len())?;
        }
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
        work: Cell::new(data.len().saturating_mul(4).saturating_add(16 << 20)),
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
    let mut budget = data.len().saturating_mul(4).saturating_add(16 << 20);
    for &(id, at) in &found {
        let bodies = objects.bodies.entry(id).or_default();
        bodies.push(&data[at..]);
        if bodies.len() > DEFINITIONS {
            return Err(check.unreadable());
        }
        // Before anything parses it.
        walk(data, at, None, &mut budget).map_err(|w| w.error(label))?;
    }
    for (at, w) in data.windows(7).enumerate() {
        if w != b"trailer" {
            continue;
        }
        let start = skip(data, at + 7, &mut budget).ok_or(check.unreadable())?;
        if data[start..].starts_with(b"<<") {
            walk(data, start, None, &mut budget).map_err(|w| w.error(label))?;
            if let Some(dict) = Dict::from_bytes(&data[start..]) {
                check.keys(&dict)?;
            }
        }
    }
    let mut packed = Vec::new();
    for &(_, at) in &found {
        let Some((dict, Some(stream))) = split(&data[at..]) else {
            continue;
        };
        if let Some(out) = check.stream(&objects, &dict, stream)? {
            let whole = |key| match dict.get_raw::<Object<'_>>(key) {
                Some(MaybeRef::NotRef(Object::Number(n))) => usize::try_from(n.as_i64()).ok(),
                _ => None,
            };
            let (Some(n), Some(first)) = (whole("N"), whole("First")) else {
                return Err(check.unreadable());
            };
            packed.push((out, n, first));
        }
    }
    // The objects inside object streams.
    for (out, n, first) in &packed {
        for (object, start, end) in places(out, *n, *first).ok_or(check.unreadable())? {
            let mut work = check.work.get();
            walk(out, start, None, &mut work).map_err(|w| w.error(label))?;
            check.work.set(work);
            let body = one_object(out, start, end).ok_or(check.unreadable())?;
            let bodies = objects.bodies.entry((object, 0)).or_default();
            bodies.push(body);
            if bodies.len() > DEFINITIONS {
                return Err(check.unreadable());
            }
        }
    }
    let (mut seen, mut open, mut roots) = (HashMap::new(), HashSet::new(), HashSet::new());
    let bodies = objects.bodies.values().flatten();
    for body in bodies {
        // Only what can hold a name is parsed.
        if matches!(body.first(), Some(b'[' | b'/' | b'<'))
            && Object::from_bytes(body).is_some_and(|o| device_n(&o))
        {
            return Err(check.unreadable());
        }
        let Some(dict) = Dict::from_bytes(body) else {
            continue;
        };
        check.keys(&dict)?;
        if name(&dict, "Type", "Type") == b"Pages" {
            check.count(&objects, &dict, &mut seen, &mut open, 0)?;
        }
        // The root of the tree, which need not say what it is.
        match dict.get_raw::<Object<'_>>("Pages") {
            Some(MaybeRef::Ref(r)) if roots.insert((r.obj_number, r.gen_number)) => {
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
