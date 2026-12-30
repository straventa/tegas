//! What a PDF draws, read before hayro draws it.
//!
//! A page of a scan PDF must be one picture and, at most, invisible text: a
//! reader could show anything else differently from what is compared. So the
//! content is read here with a small strict reader of its own, and what it does
//! not know is refused. Another PDF reader may still show a crafted file
//! differently, which is why a report speaks of its own pictures only.
//!
//! The original is only held to bounds on what its forms make hayro decode.

use hayro::hayro_syntax::content::ops::TypedInstruction as Op;
use hayro::hayro_syntax::content::TypedIter;
use hayro::hayro_syntax::object::{Array, Dict, FromBytes, MaybeRef, Name, Number, Object, Stream};
use hayro::hayro_syntax::page::{Page, Resources};
use hayro::hayro_syntax::Pdf;

use crate::{guard, Limits};

/// Operators on one page of a scan, at most. Text recognition stays far below.
const OPERATORS: usize = 200_000;
/// The decoded content of one page of a scan, at most.
const CONTENT: usize = 8 << 20;
/// Streams in the `Contents` of a page, and nested `q`, at most.
const PARTS: usize = 1000;
const SAVED: usize = 64;
/// Forms inside forms, and operators of all pages of an original, at most.
const DEPTH: usize = 12;
const ALL_OPERATORS: usize = 5_000_000;
/// Render mode 3: text that is not drawn, as text recognition lays it under a
/// scan.
const INVISIBLE: f64 = 3.0;

type M = [f64; 6];

fn times(a: M, b: M) -> M {
    [
        a[0] * b[0] + a[1] * b[2],
        a[0] * b[1] + a[1] * b[3],
        a[2] * b[0] + a[3] * b[2],
        a[2] * b[1] + a[3] * b[3],
        a[4] * b[0] + a[5] * b[2] + b[4],
        a[4] * b[1] + a[5] * b[3] + b[5],
    ]
}

/// The one picture of a page of a scan.
pub struct Placed {
    /// Its pixels in a point of the page.
    pub fine: f64,
    /// Two opposite corners, in the units of the page.
    pub corners: [(f64, f64); 2],
}

/// Whether the catalog of a scan has nothing that lets a reader show other than
/// the pages: a form, layers or a script.
pub fn plain_catalog(pdf: &Pdf) -> bool {
    let check = || {
        let xref = pdf.xref();
        let root = xref.get::<Dict<'_>>(xref.root_id())?;
        let other = ["OCProperties", "NeedsRendering", "AA"];
        if other.iter().any(|k| root.contains_key(k)) {
            return None;
        }
        if root.contains_key("OpenAction") && !goes_to_a_place(&root) {
            return None;
        }
        if root.contains_key("Names") && root.get::<Dict<'_>>("Names")?.contains_key("JavaScript") {
            return None;
        }
        if root.contains_key("AcroForm") {
            let form = root.get::<Dict<'_>>("AcroForm")?;
            let fields = form.get::<Array<'_>>("Fields")?;
            if form.contains_key("XFA") || fields.raw_iter().next().is_some() {
                return None;
            }
        }
        Some(())
    };
    check().is_some()
}

/// Whether the `OpenAction` of a catalog only shows a place in the file: an
/// explicit destination, or a `GoTo` action with nothing after it.
fn goes_to_a_place(root: &Dict<'_>) -> bool {
    if let Some(to) = root.get::<Array<'_>>("OpenAction") {
        let mut items = to.raw_iter();
        let page = matches!(
            items.next(),
            Some(MaybeRef::Ref(_) | MaybeRef::NotRef(Object::Number(_)))
        );
        let fit: [&[u8]; 8] = [
            b"XYZ", b"Fit", b"FitH", b"FitV", b"FitR", b"FitB", b"FitBH", b"FitBV",
        ];
        return page
            && matches!(
                items.next(),
                Some(MaybeRef::NotRef(Object::Name(n))) if fit.contains(&&*n)
            );
    }
    root.get::<Dict<'_>>("OpenAction").is_some_and(|action| {
        action.get::<Name<'_>>("S").is_some_and(|s| &*s == b"GoTo") && !action.contains_key("Next")
    })
}

/// The `Resources` of a page, its own or of the nearest node above it.
fn resources<'a>(page: &Page<'a>) -> Option<Dict<'a>> {
    let mut node = page.raw().clone();
    for _ in 0..SAVED {
        if node.contains_key("Resources") {
            return node.get::<Dict<'a>>("Resources");
        }
        node = node.get::<Dict<'a>>("Parent")?;
    }
    None
}

/// The decoded content of a page. `None` if a part of it does not resolve or
/// does not decode, or if it is over `most` bytes.
fn contents(page: &Page<'_>, most: usize) -> Option<Vec<u8>> {
    let raw = page.raw();
    if !raw.contains_key("Contents") {
        return Some(Vec::new());
    }
    let streams = match raw.get::<Stream<'_>>("Contents") {
        Some(stream) => vec![stream],
        None => {
            let array = raw.get::<Array<'_>>("Contents")?;
            let count = array.raw_iter().take(PARTS + 1).count();
            // This iterator ends at the first item that does not resolve.
            let streams: Vec<_> = array.iter::<Stream<'_>>().take(PARTS + 1).collect();
            if count > PARTS || streams.len() != count {
                return None;
            }
            streams
        }
    };
    let mut out = Vec::new();
    for stream in streams {
        out.extend(stream.decoded().ok()?.iter());
        out.push(b' ');
        if out.len() > most {
            return None;
        }
    }
    Some(out)
}

enum Token<'a> {
    Number(f64),
    Name(Name<'a>),
    Text,
    /// An array of strings and numbers, as `TJ` takes it; `true` when it holds
    /// numbers only.
    List(bool),
    /// An inline property list that names no optional content.
    Properties,
    Operator(&'a [u8]),
}

fn regular(b: u8) -> bool {
    !matches!(
        b,
        0 | 9
            | 10
            | 12
            | 13
            | 32
            | b'('
            | b')'
            | b'<'
            | b'>'
            | b'['
            | b']'
            | b'{'
            | b'}'
            | b'/'
            | b'%'
    )
}

struct Reader<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn space(&mut self) {
        while matches!(self.data.get(self.at), Some(0 | 9 | 10 | 12 | 13 | 32)) {
            self.at += 1;
        }
    }

    fn run(&mut self) -> &'a [u8] {
        let start = self.at;
        while self.data.get(self.at).is_some_and(|&b| regular(b)) {
            self.at += 1;
        }
        &self.data[start..self.at]
    }

    fn number(word: &[u8]) -> Option<f64> {
        let digits = word.strip_prefix(b"-").or_else(|| word.strip_prefix(b"+"));
        let digits = digits.unwrap_or(word);
        let plain = digits.iter().all(|&b| b.is_ascii_digit() || b == b'.')
            && digits.iter().any(u8::is_ascii_digit);
        let value: f64 = std::str::from_utf8(word).ok()?.parse().ok()?;
        (plain && value.abs() < 1e7).then_some(value)
    }

    /// A string, literal or hexadecimal, that starts here.
    fn text(&mut self) -> Option<()> {
        if self.data.get(self.at) == Some(&b'<') {
            self.at += 1;
            loop {
                let b = *self.data.get(self.at)?;
                self.at += 1;
                match b {
                    b'>' => return Some(()),
                    b if b.is_ascii_hexdigit() || matches!(b, 0 | 9 | 10 | 12 | 13 | 32) => {}
                    _ => return None,
                }
            }
        }
        let mut open = 0usize;
        loop {
            let b = *self.data.get(self.at)?;
            self.at += 1;
            match b {
                b'\\' => self.at += 1,
                b'(' => open += 1,
                b')' => {
                    open = open.checked_sub(1)?;
                    if open == 0 {
                        return Some(());
                    }
                }
                _ => {}
            }
        }
    }

    fn name(&mut self) -> Option<Name<'a>> {
        let start = self.at;
        self.at += 1;
        self.run();
        let name = Name::from_bytes(&self.data[start..self.at])?;
        Some(name)
    }

    /// An inline dictionary that starts here: names, each with a plain value,
    /// and nothing that speaks of optional content.
    fn properties(&mut self, depth: usize) -> Option<()> {
        self.at += 2;
        loop {
            self.space();
            if self.data.get(self.at..)?.starts_with(b">>") {
                self.at += 2;
                return Some(());
            }
            if self.data.get(self.at) != Some(&b'/') || layer(&self.name()?) {
                return None;
            }
            self.value(depth)?;
        }
    }

    fn value(&mut self, depth: usize) -> Option<()> {
        if depth > 4 {
            return None;
        }
        self.space();
        match *self.data.get(self.at)? {
            b'/' => (!layer(&self.name()?)).then_some(()),
            b'<' if self.data.get(self.at + 1) == Some(&b'<') => self.properties(depth + 1),
            b'(' | b'<' => self.text(),
            b'[' => {
                self.at += 1;
                loop {
                    self.space();
                    if self.data.get(self.at) == Some(&b']') {
                        self.at += 1;
                        return Some(());
                    }
                    self.value(depth + 1)?;
                }
            }
            _ => {
                let word = self.run();
                let plain = matches!(word, b"true" | b"false" | b"null");
                (plain || Self::number(word).is_some()).then_some(())
            }
        }
    }

    /// The next token, `Ok(None)` at the end. Comments and all else that is not
    /// named here are an error.
    fn next(&mut self) -> Result<Option<Token<'a>>, ()> {
        self.space();
        let Some(&first) = self.data.get(self.at) else {
            return Ok(None);
        };
        let token = match first {
            b'/' => Token::Name(self.name().ok_or(())?),
            b'<' if self.data.get(self.at + 1) == Some(&b'<') => {
                self.properties(0).ok_or(())?;
                Token::Properties
            }
            b'(' | b'<' => {
                self.text().ok_or(())?;
                Token::Text
            }
            b'[' => {
                self.at += 1;
                let mut numbers = true;
                loop {
                    self.space();
                    match self.data.get(self.at).ok_or(())? {
                        b']' => break,
                        b'(' | b'<' => {
                            numbers = false;
                            self.text().ok_or(())?;
                        }
                        _ => {
                            Self::number(self.run()).ok_or(())?;
                        }
                    }
                }
                self.at += 1;
                Token::List(numbers)
            }
            b if regular(b) => {
                let word = self.run();
                if matches!(b, b'0'..=b'9' | b'+' | b'-' | b'.') {
                    Token::Number(Self::number(word).ok_or(())?)
                } else {
                    Token::Operator(word)
                }
            }
            _ => return Err(()),
        };
        Ok(Some(token))
    }
}

/// The names by which optional content is spoken of.
fn layer(name: &[u8]) -> bool {
    matches!(name, b"OC" | b"OCG" | b"OCGs" | b"OCMD" | b"OCProperties")
}

/// Whether the property list of a marked content operator, inline or named in
/// the resources, holds no optional content.
fn no_layer(properties: &Token<'_>, resources: &Dict<'_>) -> bool {
    let name = match properties {
        Token::Properties => return true,
        Token::Name(name) => name,
        _ => return false,
    };
    resources
        .get::<Dict<'_>>("Properties")
        .and_then(|all| all.get::<Dict<'_>>(&**name))
        .is_some_and(|set| {
            let typed = !set.contains_key("Type")
                || set.get::<Name<'_>>("Type").is_some_and(|t| !layer(&t));
            typed && set.keys().all(|key| !layer(&key))
        })
}

/// Whether a graphics state changes nothing of how a picture is painted.
fn harmless(set: &Dict<'_>) -> bool {
    set.keys().all(|key| match &*key {
        b"Type" | b"AIS" | b"TK" | b"SA" | b"OP" | b"op" | b"OPM" | b"SM" => true,
        b"CA" | b"ca" => set.get::<Number>(&*key).is_some_and(|n| n.as_f64() == 1.0),
        b"BM" => set
            .get::<Name<'_>>(&*key)
            .is_some_and(|n| matches!(&*n, b"Normal" | b"Compatible")),
        b"SMask" => set.get::<Name<'_>>(&*key).is_some_and(|n| &*n == b"None"),
        _ => false,
    })
}

#[derive(Clone, Copy)]
struct State {
    ctm: M,
    mode: f64,
}

/// The name of the one picture that the content draws, and where; `None` for
/// anything but that and invisible text.
fn read<'a>(data: &'a [u8], resources: &Dict<'_>) -> Option<(Name<'a>, M)> {
    let mut reader = Reader { data, at: 0 };
    let mut state = State {
        ctm: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        mode: 0.0,
    };
    let (mut saved, mut operands) = (Vec::new(), Vec::new());
    let (mut inside, mut picture, mut left) = (false, None, OPERATORS);
    // Marked content that is open.
    let mut marked = 0usize;
    while let Some(token) = reader.next().ok()? {
        let Token::Operator(operator) = token else {
            if operands.len() == 32 {
                return None;
            }
            operands.push(token);
            continue;
        };
        left = left.checked_sub(1)?;
        let numbers: Vec<f64> = operands
            .iter()
            .filter_map(|t| match t {
                Token::Number(n) => Some(*n),
                _ => None,
            })
            .collect();
        let all = numbers.len() == operands.len();
        let count = |n: usize| all && numbers.len() == n;
        let fits = match operator {
            b"q" => {
                saved.push(state);
                !inside && count(0) && saved.len() <= SAVED
            }
            b"Q" => {
                state = saved.pop()?;
                !inside && count(0)
            }
            b"cm" => {
                let m: M = numbers.as_slice().try_into().ok()?;
                state.ctm = times(m, state.ctm);
                !inside && all
            }
            b"Do" => match operands.as_slice() {
                [Token::Name(name)] if !inside && picture.is_none() => {
                    picture = Some((name.clone(), state.ctm));
                    true
                }
                _ => false,
            },
            b"BT" => {
                let was = std::mem::replace(&mut inside, true);
                !was && count(0)
            }
            b"ET" => std::mem::replace(&mut inside, false) && count(0),
            b"Tc" | b"Tw" | b"Tz" | b"TL" | b"Ts" => count(1),
            // How lines and colours are drawn, of which a picture has none.
            b"i" | b"w" | b"J" | b"j" | b"M" => count(1),
            b"ri" => matches!(operands.as_slice(), [Token::Name(_)]),
            b"d" => matches!(operands.as_slice(), [Token::List(true), Token::Number(_)]),
            // Marks for programs, which show and hide nothing.
            b"BMC" | b"MP" => {
                marked += usize::from(operator == b"BMC");
                matches!(operands.as_slice(), [Token::Name(tag)] if !layer(tag))
            }
            b"BDC" | b"DP" => {
                marked += usize::from(operator == b"BDC");
                matches!(
                    operands.as_slice(),
                    [Token::Name(tag), set] if !layer(tag) && no_layer(set, resources)
                )
            }
            b"EMC" => {
                marked = marked.checked_sub(1)?;
                count(0)
            }
            b"Tr" => {
                state.mode = *numbers.first()?;
                count(1)
            }
            b"Tf" => matches!(operands.as_slice(), [Token::Name(_), Token::Number(_)]),
            b"Td" | b"TD" => inside && count(2),
            b"Tm" => inside && count(6),
            b"T*" => inside && count(0),
            b"Tj" | b"'" | b"TJ" | b"\"" => {
                let shape = match operator {
                    b"TJ" => matches!(operands.as_slice(), [Token::List(_)]),
                    b"\"" => matches!(
                        operands.as_slice(),
                        [Token::Number(_), Token::Number(_), Token::Text]
                    ),
                    _ => matches!(operands.as_slice(), [Token::Text]),
                };
                inside && state.mode == INVISIBLE && shape
            }
            b"gs" => match operands.as_slice() {
                [Token::Name(name)] => resources
                    .get::<Dict<'_>>("ExtGState")
                    .and_then(|all| all.get::<Dict<'_>>(&**name))
                    .is_some_and(|set| harmless(&set)),
                _ => false,
            },
            b"g" | b"G" => count(1),
            b"rg" | b"RG" => count(3),
            b"k" | b"K" => count(4),
            b"sc" | b"SC" | b"scn" | b"SCN" => all && !numbers.is_empty(),
            b"cs" | b"CS" => {
                matches!(operands.as_slice(), [Token::Name(n)] if &**n != b"Pattern")
            }
            _ => false,
        };
        if !fits {
            return None;
        }
        operands.clear();
    }
    let done = operands.is_empty() && saved.is_empty() && !inside && marked == 0;
    picture.filter(|_| done)
}

/// Whether the picture can be decoded as it says, and the sides it has.
fn sides(picture: &Stream<'_>) -> Option<(u32, u32)> {
    let dict = picture.dict();
    let other = ["SMask", "Mask", "SMaskInData", "OC", "Alternates", "OPI"];
    if other.iter().any(|k| dict.contains_key(k)) || &*dict.get::<Name<'_>>("Subtype")? != b"Image"
    {
        return None;
    }
    let get = |long, short| dict.get::<u32>(long).or_else(|| dict.get::<u32>(short));
    let (w, h) = (get("Width", "W")?, get("Height", "H")?);
    // A colour space that does not resolve would be taken for grey.
    let unresolved = ["ColorSpace", "CS"]
        .iter()
        .any(|k| dict.contains_key(k) && dict.get::<Object<'_>>(k).is_none());
    let filter = match dict.get::<Name<'_>>("Filter") {
        Some(name) => name,
        None => {
            let array = dict.get::<Array<'_>>("Filter")?;
            let mut names = array.iter::<Name<'_>>();
            let name = names.next()?;
            if array.raw_iter().count() != 1 {
                return None;
            }
            name
        }
    };
    let parms = dict.get::<Dict<'_>>("DecodeParms").or_else(|| {
        dict.get::<Array<'_>>("DecodeParms")?
            .iter::<Dict<'_>>()
            .next()
    });
    let fits = match &*filter {
        b"FlateDecode" => true,
        // Readers take the size from the frame of a JPEG, not from the file.
        b"DCTDecode" => guard::jpeg_size(&picture.raw_data()) == Some((u64::from(w), u64::from(h))),
        b"CCITTFaxDecode" => {
            let get = |key, absent| {
                parms.as_ref().map_or(Some(absent), |p| {
                    if p.contains_key(key) {
                        p.get::<u32>(key)
                    } else {
                        Some(absent)
                    }
                })
            };
            get("Columns", 1728) == Some(w) && get("Rows", h) == Some(h)
        }
        _ => false,
    };
    (fits && !unresolved && w > 0 && h > 0).then_some((w, h))
}

/// The one picture of a page of a scan, or `None` when the page holds more, or
/// something that this does not know.
pub fn only(page: &Page<'_>, limits: &Limits) -> Option<Placed> {
    let raw = page.raw();
    if raw.contains_key("AA") {
        return None;
    }
    if raw.contains_key("Annots") && raw.get::<Array<'_>>("Annots")?.raw_iter().next().is_some() {
        return None;
    }
    let resources = resources(page)?;
    // A default colour space changes how some readers paint the picture.
    if resources.contains_key("ColorSpace") {
        let spaces = resources.get::<Dict<'_>>("ColorSpace")?;
        let default = ["DefaultGray", "DefaultRGB", "DefaultCMYK"];
        if default.iter().any(|k| spaces.contains_key(k)) {
            return None;
        }
    }
    let data = contents(page, CONTENT)?;
    let (name, m) = read(&data, &resources)?;
    let picture = resources
        .get::<Dict<'_>>("XObject")?
        .get::<Stream<'_>>(&*name)?;
    let (w, h) = sides(&picture)?;
    if u64::from(w) * u64::from(h) > limits.max_pixels {
        return None;
    }
    // Upright, or turned by quarters; not slanted and not mirrored.
    let small = 1e-4 * (m[0].abs() + m[1].abs() + m[2].abs() + m[3].abs());
    let square = (m[1].abs() <= small && m[2].abs() <= small)
        || (m[0].abs() <= small && m[3].abs() <= small);
    let fine = (f64::from(w) / m[0].hypot(m[1])).min(f64::from(h) / m[2].hypot(m[3]));
    if !square || m[0] * m[3] - m[1] * m[2] <= 0.0 || !fine.is_finite() {
        return None;
    }
    Some(Placed {
        fine,
        corners: [(m[4], m[5]), (m[0] + m[2] + m[4], m[1] + m[3] + m[5])],
    })
}

struct Budget<'a> {
    limits: &'a Limits,
    bytes: usize,
    operators: usize,
}

impl Budget<'_> {
    fn draw(&mut self, data: &[u8], resources: &Resources<'_>, depth: usize) -> Option<()> {
        self.bytes = self.bytes.checked_sub(data.len() + 64)?;
        guard::content(data, self.limits).ok()?;
        let mut ops = TypedIter::new(data);
        while let Some(op) = ops.next() {
            self.operators = self.operators.checked_sub(1)?;
            let Op::XObject(x) = op else {
                continue;
            };
            let Some(object) = resources.get_x_object(x.0) else {
                continue;
            };
            let dict = object.dict();
            if dict
                .get::<Name<'_>>("Subtype")
                .is_none_or(|n| &*n != b"Form")
            {
                continue;
            }
            if depth == DEPTH {
                return None;
            }
            let data = object.decoded().ok()?;
            let own = dict.get::<Dict<'_>>("Resources").unwrap_or_default();
            let resources = Resources::from_parent(own, resources.clone());
            self.draw(&data, &resources, depth + 1)?;
        }
        Some(())
    }
}

/// Whether drawing every page of an original once stays within the bounds: its
/// content and its forms are decoded each time they are drawn.
pub fn bounded(pdf: &Pdf, limits: &Limits) -> bool {
    let mut budget = Budget {
        limits,
        bytes: limits.max_bytes.saturating_mul(4),
        operators: ALL_OPERATORS,
    };
    pdf.pages().iter().all(|page| {
        contents(page, budget.bytes)
            .and_then(|data| budget.draw(&data, page.resources(), 0))
            .is_some()
    })
}
