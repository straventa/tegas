//! PDF output with Typst. The page layout is the fixed text of
//! `template.typ`. The document reaches it as values in `sys.inputs`, so its
//! text is never read as markup or code.

use std::collections::BTreeSet;

use sha2::{Digest, Sha256};
use tegas_core::ast::RowKind;
use tegas_core::math;
use tegas_core::page_code::{payload, printed as printed_code};
use tegas_core::Report;
use tegas_theme::{font_family, Facts, Layout, PageSize, Palette, Theme, Title, FONTS, MATHS};
use typst::diag::{FileError, FileResult, SourceDiagnostic};
use typst::foundations::{Array, Bytes, Datetime, Dict, Duration, Smart, Str, Value};
use typst::layout::{Frame, FrameItem, Point};
use typst::syntax::{FileId, Source};
use typst::text::{Font, FontBook, TextItem};
use typst::utils::LazyHash;
use typst::{Library, LibraryExt, World};
use typst_layout::PagedDocument;
use typst_pdf::{PdfOptions, PdfStandard, PdfStandards, Timestamp};

use qrcodegen::{Mask, QrCode, QrCodeEcc, QrSegment, Version};

use crate::model::{self, Block, Node};
use crate::{Attachments, RenderError, SignaturePage, Stamp};

pub(crate) const TEMPLATE: &str = include_str!("template.typ");

/// The font for characters the theme fonts do not have. Its licence is beside
/// the file.
pub(crate) const SYMBOLS: &[u8] = include_bytes!("../fonts/DejaVuSansMono.ttf");

/// A line may break here. The source of a document cannot hold this character.
const MARK: char = '\u{fdd0}';

/// The most blocks, list items, table cells and line feeds in one
/// PDF, and the most characters. Memory use grows with both.
const MOST_PIECES: usize = 10_000;
const MOST_CHARS: usize = 500_000;
const MOST_PIXELS: u64 = 220_000_000;

/// PDF/A-3b. An added signature page is not tagged, so no "a" level is claimed.
const STANDARD: PdfStandard = PdfStandard::A_3b;

struct Memory {
    library: LazyHash<Library>,
    book: LazyHash<FontBook>,
    fonts: Vec<Font>,
    main: Source,
}

impl World for Memory {
    fn library(&self) -> &LazyHash<Library> {
        &self.library
    }
    fn book(&self) -> &LazyHash<FontBook> {
        &self.book
    }
    fn main(&self) -> FileId {
        self.main.id()
    }
    fn source(&self, id: FileId) -> FileResult<Source> {
        if id == self.main.id() {
            Ok(self.main.clone())
        } else {
            Err(FileError::AccessDenied)
        }
    }
    fn file(&self, _: FileId) -> FileResult<Bytes> {
        Err(FileError::AccessDenied)
    }
    fn font(&self, index: usize) -> Option<Font> {
        self.fonts.get(index).cloned()
    }
    fn today(&self, _: Option<Duration>) -> Option<Datetime> {
        None
    }
}

fn text(s: impl Into<String>) -> Value {
    Value::Str(Str::from(s.into()))
}

fn list(items: impl IntoIterator<Item = Value>) -> Value {
    Value::Array(items.into_iter().collect::<Array>())
}

fn dict<'a>(members: impl IntoIterator<Item = (&'a str, Value)>) -> Value {
    Value::Dict(
        members
            .into_iter()
            .map(|(k, v)| (Str::from(k), v))
            .collect(),
    )
}

/// Lets a very long word break, so that it cannot run off the page. A break is
/// wanted after a separator, else after 8 characters.
fn breakable(words: &str, most: usize) -> String {
    let mut out = String::new();
    for piece in words.split_inclusive([' ', '\n']) {
        let long = piece.trim_end().chars().count() > most;
        let mut run = 0;
        let mut last = ' ';
        for c in piece.chars().filter(|c| *c != MARK) {
            if long && run > 0 && (run == 8 || ".@/_-=".contains(last)) {
                out.push(MARK);
                run = 0;
            }
            out.push(c);
            run += 1;
            last = c;
        }
    }
    out
}

fn chars(word: &str) -> Value {
    list(word.chars().map(text))
}

/// A formula as a flat list: each part comes after its own parts and names them
/// by their places. The template builds it in one loop, as a function that
/// called itself for each level would meet Typst's limit of 80 calls.
fn formula(nodes: &[math::Node]) -> Value {
    let mut all = Vec::new();
    row(nodes, &mut all);
    list(all)
}

fn put(value: Value, all: &mut Vec<Value>) -> Value {
    all.push(value);
    Value::Int(i64::try_from(all.len() - 1).unwrap_or(i64::MAX))
}

/// Puts the nodes of a row into the list, and gives the place of the row.
fn row(nodes: &[math::Node], all: &mut Vec<Value>) -> Value {
    match nodes {
        [one] => part(one, all),
        _ => {
            let places: Vec<Value> = nodes.iter().map(|n| part(n, all)).collect();
            put(list(places), all)
        }
    }
}

fn part(node: &math::Node, all: &mut Vec<Value>) -> Value {
    use math::{Accent, Node, Style};
    let some = |part: &Option<Vec<Node>>, all: &mut Vec<Value>| {
        part.as_deref().map_or(Value::None, |nodes| row(nodes, all))
    };
    let value = match node {
        Node::Symbol(c) => text(*c),
        Node::Number(digits) => text(digits.clone()),
        Node::Group(inner) => return row(inner, all),
        Node::Frac(a, b) | Node::Binom(a, b) => {
            let kind = if matches!(node, Node::Frac(..)) {
                "frac"
            } else {
                "binom"
            };
            let (a, b) = (row(a, all), row(b, all));
            dict([("k", text(kind)), ("a", a), ("b", b)])
        }
        Node::Root { index, body } => {
            let (index, body) = (some(index, all), row(body, all));
            dict([("k", text("root")), ("i", index), ("x", body)])
        }
        Node::Attach {
            base,
            sub,
            sup,
            primes,
        } => {
            // Typst sets the scripts of a relation sign under and over it.
            let limits = match &**base {
                Node::Symbol(c) => math::takes_limits(*c),
                Node::Operator { limits, .. } => *limits,
                _ => false,
            };
            let base = part(base, all);
            let (top, bottom) = (some(sup, all), some(sub, all));
            dict([
                ("k", text("attach")),
                ("x", base),
                ("l", Value::Bool(limits)),
                ("t", top),
                ("b", bottom),
                ("p", Value::Int(i64::from(*primes))),
            ])
        }
        Node::Operator { name, limits } => dict([
            ("k", text("op")),
            ("t", text(name.clone())),
            ("limits", Value::Bool(*limits)),
        ]),
        Node::Fence { open, close, body } => {
            let side = |c: &Option<char>| c.map_or(Value::None, text);
            let body = row(body, all);
            dict([
                ("k", text("fence")),
                ("o", side(open)),
                ("c", side(close)),
                ("x", body),
            ])
        }
        Node::Style(style, word) => {
            let style = match style {
                Style::Blackboard => "bb",
                Style::Script => "cal",
                Style::Bold => "bf",
                Style::Upright => "rm",
            };
            dict([("k", text("style")), ("s", text(style)), ("x", chars(word))])
        }
        Node::Text(words) => dict([("k", text("text")), ("t", text(words.clone()))]),
        Node::Accent(accent, body) => {
            let body = row(body, all);
            match accent.mark() {
                Some(mark) => dict([("k", text("accent")), ("a", text(mark)), ("x", body)]),
                None if *accent == Accent::Overline => dict([("k", text("over")), ("x", body)]),
                None => dict([("k", text("under")), ("x", body)]),
            }
        }
        Node::Space(space) => dict([
            ("k", text("space")),
            ("w", Value::Float(f64::from(space.mu()) / 18.0)),
        ]),
        Node::Env(env, rows) => {
            let rows: Vec<Value> = rows
                .iter()
                .map(|cells| {
                    let places: Vec<Value> = cells.iter().map(|c| row(c, all)).collect();
                    list(places)
                })
                .collect();
            dict([
                ("k", text("env")),
                ("n", text(env.name())),
                ("rows", list(rows)),
            ])
        }
    };
    put(value, all)
}

/// `depth` is how deep in lists the text stands, for a formula that must fit
/// the page. A table has none: it makes itself fit.
fn math_value(math: &model::Formula, depth: Option<i64>) -> Value {
    dict([
        ("k", text("math")),
        ("x", formula(&math.tree)),
        ("src", text(math.source.clone())),
        ("depth", depth.map_or(Value::None, Value::Int)),
    ])
}

/// `most` is the longest word left whole.
fn inline(nodes: &[Node], most: usize, depth: Option<i64>) -> Value {
    let one =
        |kind: &str, body: &[Node]| dict([("k", text(kind)), ("c", inline(body, most, depth))]);
    list(nodes.iter().map(|node| match node {
        Node::Text(t) => text(breakable(t, most)),
        Node::Code(t) => dict([("k", text("code")), ("t", text(breakable(t, most)))]),
        Node::Emph(c) => one("emph", c),
        Node::Strong(c) => one("strong", c),
        // A short value, kept on one line.
        Node::Keep(c) => dict([("k", text("keep")), ("c", inline(c, usize::MAX, depth))]),
        Node::Mono(c) => one("mono", c),
        Node::Url(url, c) => dict([
            ("k", text("url")),
            ("u", text(url.clone())),
            ("c", inline(c, most, depth)),
        ]),
        Node::Jump(n, c) => dict([
            ("k", text("jump")),
            ("u", text(format!("t{n}"))),
            ("c", inline(c, most, depth)),
        ]),
        Node::Anchor(n) => dict([("k", text("anchor")), ("u", text(format!("t{n}")))]),
        Node::Math(math) => math_value(math, depth),
    }))
}

/// How much there is to lay out.
#[derive(Default)]
struct Size {
    pieces: usize,
    chars: usize,
}

impl Size {
    fn text(&mut self, text: &str) {
        self.pieces = self.pieces.saturating_add(text.matches('\n').count());
        self.chars = self.chars.saturating_add(text.chars().count());
    }

    fn formula(&mut self, math: &model::Formula) {
        self.pieces = self.pieces.saturating_add(1);
        self.text(&math.source);
    }

    fn inline(&mut self, nodes: &[Node]) {
        for node in nodes {
            match node {
                Node::Text(t) | Node::Code(t) => self.text(t),
                Node::Emph(c)
                | Node::Strong(c)
                | Node::Keep(c)
                | Node::Mono(c)
                | Node::Url(_, c)
                | Node::Jump(_, c) => self.inline(c),
                Node::Math(math) => self.formula(math),
                Node::Anchor(_) => {}
            }
        }
    }

    fn blocks(&mut self, blocks: &[Block]) {
        for block in blocks {
            self.pieces = self.pieces.saturating_add(1);
            match block {
                Block::Heading { content, .. } | Block::Paragraph(content) => self.inline(content),
                Block::List { items, .. } => {
                    for item in items {
                        self.pieces = self.pieces.saturating_add(1);
                        self.blocks(item);
                    }
                }
                Block::Note(blocks) => self.blocks(blocks),
                Block::Code { text, .. } => self.text(text),
                Block::Math(math) => self.formula(math),
                Block::Image { alt, .. } => self.text(alt),
                Block::Table { columns, rows, .. } => {
                    for column in columns {
                        self.text(&column.name);
                    }
                    for cell in rows.iter().flat_map(|r| &r.cells) {
                        self.pieces = self.pieces.saturating_add(1);
                        self.inline(cell);
                    }
                }
            }
        }
    }

    fn check(&self) -> Result<(), RenderError> {
        if self.pieces > MOST_PIECES {
            return Err(RenderError::TooLarge(
                "It has more than 10000 blocks, list items, table cells and lines. Split the document",
            ));
        }
        if self.chars > MOST_CHARS {
            return Err(RenderError::TooLarge(
                "It has more than 500000 characters. Split the document",
            ));
        }
        Ok(())
    }
}

/// Every picture is held decoded while the PDF is made.
fn pictures<'a>(blocks: &'a [Block], out: &mut BTreeSet<&'a str>) {
    for block in blocks {
        match block {
            Block::Image { path, .. } => {
                out.insert(path);
            }
            Block::List { items, .. } => items.iter().for_each(|item| pictures(item, out)),
            Block::Note(blocks) => pictures(blocks, out),
            _ => {}
        }
    }
}

/// A row with this much text may be too tall to stay on one page.
fn long<'a>(cells: impl Iterator<Item = &'a str>) -> bool {
    let mut total = 0;
    for cell in cells {
        total += cell.chars().count();
        if cell.contains('\n') || total >= 80 {
            return true;
        }
    }
    false
}

fn plain(nodes: &[Node], out: &mut String) {
    for node in nodes {
        match node {
            Node::Text(t) | Node::Code(t) => out.push_str(t),
            Node::Emph(c)
            | Node::Strong(c)
            | Node::Keep(c)
            | Node::Mono(c)
            | Node::Url(_, c)
            | Node::Jump(_, c) => plain(c, out),
            Node::Math(math) => out.push_str(&math.source),
            Node::Anchor(_) => {}
        }
    }
}

/// The title for the metadata, the first page and the footer.
fn titles(title: &str) -> [(&'static str, Value); 3] {
    let mut short: String = title.chars().take(300).collect();
    if short.len() < title.len() {
        short.push('…');
    }
    [
        ("title", text(title)),
        ("shown", text(breakable(title, 16))),
        ("short", text(short)),
    ]
}

fn blocks(source: &[Block], attachments: &Attachments, depth: i64) -> Result<Value, RenderError> {
    let mut out = Vec::new();
    for block in source {
        out.push(match block {
            Block::Heading {
                level,
                content,
                listed,
            } => {
                let level = ("level", Value::Int(*level as i64 - 1));
                let c = ("c", inline(content, 24, Some(depth)));
                let k = ("k", text("heading"));
                match listed {
                    Some(n) => dict([k, level, c, ("id", text(format!("h{n}")))]),
                    None => dict([k, level, c]),
                }
            }
            Block::Paragraph(c) => dict([("k", text("par")), ("c", inline(c, 40, Some(depth)))]),
            Block::Math(math) => dict([("k", text("block")), ("f", math_value(math, Some(depth)))]),
            Block::List {
                ordered,
                tight,
                items,
            } => {
                let mut all = Vec::new();
                for item in items {
                    all.push(blocks(item, attachments, depth + 1)?);
                }
                dict([
                    ("k", text("list")),
                    ("ordered", Value::Bool(*ordered)),
                    ("tight", Value::Bool(*tight)),
                    ("items", list(all)),
                ])
            }
            // A formula in a note has the room of one list level less.
            Block::Note(inner) => dict([
                ("k", text("note")),
                ("blocks", blocks(inner, attachments, depth + 1)?),
            ]),
            Block::Code { language, text: t } => dict([
                ("k", text("code")),
                ("lang", text(language.clone())),
                // The last line feed would show as an empty line.
                ("t", text(breakable(t.strip_suffix('\n').unwrap_or(t), 56))),
            ]),
            Block::Image { anchor, alt, path } => {
                let (bytes, _) = model::image(path, attachments)?;
                dict([
                    ("k", text("image")),
                    ("u", text(format!("t{anchor}"))),
                    ("anchor", Value::Bool(*anchor > 0)),
                    ("alt", text(alt.clone())),
                    ("caption", text(breakable(alt, 40))),
                    ("data", Value::Bytes(Bytes::new(bytes.to_vec()))),
                ])
            }
            Block::Table {
                columns,
                rows,
                signers,
            } => {
                let head = columns.iter().map(|c| {
                    let name = text(breakable(&c.name, 24));
                    if c.pen {
                        dict([("name", name), ("pen", Value::Bool(true))])
                    } else {
                        dict([("name", name)])
                    }
                });
                let lines = rows.iter().map(|row| {
                    let cells: Vec<String> = row
                        .cells
                        .iter()
                        .map(|c| {
                            let mut all = String::new();
                            plain(c, &mut all);
                            all
                        })
                        .collect();
                    dict([
                        ("total", Value::Bool(row.kind != RowKind::Data)),
                        ("long", Value::Bool(long(cells.iter().map(String::as_str)))),
                        ("cells", list(row.cells.iter().map(|c| inline(c, 32, None)))),
                    ])
                });
                let table = [
                    ("k", text("table")),
                    ("head", list(head)),
                    ("right", list(columns.iter().map(|c| Value::Bool(c.right)))),
                    ("rows", list(lines)),
                ];
                let number = |i: usize| Value::Int(i as i64);
                let signers = signers.iter().map(|s| {
                    let lines = s
                        .lines
                        .iter()
                        .map(|&(i, pen)| dict([("i", number(i)), ("pen", Value::Bool(pen))]));
                    let head = list(s.head.iter().map(|&i| number(i)));
                    ("signers", dict([("head", head), ("lines", list(lines))]))
                });
                dict(table.into_iter().chain(signers))
            }
        });
    }
    Ok(list(out))
}

fn contents(source: &model::Contents, most: usize) -> Value {
    let lines = source.lines.iter().enumerate().map(|(i, line)| {
        dict([
            ("level", Value::Int(line.level as i64 - 2)),
            ("id", text(format!("h{}", i + 1))),
            ("c", inline(&line.content, most, Some(0))),
        ])
    });
    dict([("title", text(source.title)), ("lines", list(lines))])
}

/// The name the engine gives a theme font. It is not always the family name:
/// Typst takes a word such as `Narrow` for the width and cuts it off.
fn engine_font(name: &str) -> Result<String, RenderError> {
    font_family(name)
        .and_then(|family| family.files.first())
        .and_then(|file| Font::iter(Bytes::new(file.bytes)).next())
        .map(|font| font.info().family.clone())
        .ok_or_else(|| {
            RenderError::Engine(format!("this program was built without the font {name}"))
        })
}

/// What the template needs to know about the fonts and the layout.
fn style(theme: &Theme, layout: Layout) -> Result<[(&'static str, Value); 4], RenderError> {
    // Its digits differ in width unless a table asks for one width.
    let tabular = theme.text_font == "Atkinson Hyperlegible Next";
    let lay = dict([
        ("title", text(layout.title.name())),
        ("facts", text(layout.facts.name())),
        ("headings", text(layout.headings.name())),
        ("tables", text(layout.tables.name())),
        ("edge", text(layout.edge.name())),
        ("footer", text(layout.footer.name())),
        ("wide", text(layout.wide.name())),
    ]);
    Ok([
        ("font", text(engine_font(&theme.text_font)?)),
        ("mono", text(engine_font(&theme.code_font)?)),
        ("display", text(engine_font(&theme.heading_font)?)),
        (
            "lay",
            dict([("choices", lay), ("tabular", Value::Bool(tabular))]),
        ),
    ])
}

/// The settings that come from the theme. Only checked lengths and colours are
/// written as code here; nothing from a document.
fn preamble(theme: &Theme) -> String {
    let colors = Palette::of(theme);
    let paper = match theme.page_size {
        PageSize::A4 => "a4",
        PageSize::A5 => "a5",
        PageSize::Letter => "us-letter",
        PageSize::Legal => "us-legal",
    };
    let m = &theme.margin;
    let s = &theme.sizes;
    let color = |c: &str| {
        let hex: String = c.chars().filter(char::is_ascii_hexdigit).collect();
        format!("rgb(\"{hex}\")")
    };
    format!(
        "#let th = (paper: \"{paper}\", margin: (top: {}, right: {}, bottom: {}, left: {}), \
         size: {}, code: {}, table: {}, title: {}, headings: ({}, {}, {}, {}, {}), \
         leading: ({} - 1) * 1em, footer: {}, text: {}, muted: {}, accent: {}, line: {}, fill: {}, \
         background: {})\n",
        m.top,
        m.right,
        m.bottom,
        m.left,
        s.text,
        s.code,
        s.table,
        s.title,
        s.headings[0],
        s.headings[1],
        s.headings[2],
        s.headings[3],
        s.headings[4],
        theme.line_height,
        s.footer,
        color(&colors.text),
        color(&colors.muted),
        color(&colors.accent),
        color(&colors.line),
        color(&colors.fill),
        color(&colors.background),
    )
}

/// The language and region for Typst, from a tag such as `en-GB`.
fn language(tag: Option<&str>) -> (String, Value) {
    let mut parts = tag.unwrap_or("en").split('-');
    let lang = parts
        .next()
        .filter(|l| matches!(l.len(), 2 | 3) && l.bytes().all(|b| b.is_ascii_alphabetic()))
        .unwrap_or("en");
    let region = parts
        .find(|r| r.len() == 2 && r.bytes().all(|b| b.is_ascii_alphabetic()))
        .map_or(Value::None, text);
    (lang.to_ascii_lowercase(), region)
}

fn messages(errors: &[SourceDiagnostic]) -> String {
    errors
        .first()
        .map_or_else(|| "unknown error".into(), |e| e.message.to_string())
}

/// The maths font is there only for a document with `maths`. In such a document
/// Typst may also take from it a character that the other fonts lack, so a
/// formula can change how such a character of ordinary text looks.
fn world(theme: &Theme, data: Value, maths: bool) -> Memory {
    // Only the fonts of the theme, so that no other family takes over a
    // character that they lack.
    let used = [&theme.text_font, &theme.code_font, &theme.heading_font];
    let fonts: Vec<Font> = FONTS
        .iter()
        .filter(|family| used.iter().any(|name| *name == family.name))
        .chain(maths.then_some(&MATHS))
        .flat_map(|family| family.files)
        .map(|file| file.bytes)
        .chain([SYMBOLS])
        .flat_map(|bytes| Font::iter(Bytes::new(bytes)))
        .collect();
    let mut inputs = Dict::new();
    inputs.insert(Str::from("doc"), data);
    Memory {
        library: LazyHash::new(Library::builder().with_inputs(inputs).build()),
        book: LazyHash::new(FontBook::from_fonts(&fonts)),
        fonts,
        main: Source::detached(preamble(theme) + TEMPLATE),
    }
}

/// Every run of text with its place on the page.
fn runs<'a>(frame: &'a Frame, at: Point, out: &mut Vec<(Point, &'a TextItem)>) {
    for (position, item) in frame.items() {
        let position = *position + at;
        match item {
            FrameItem::Group(group) => {
                let shift = Point::new(group.transform.tx, group.transform.ty);
                runs(&group.frame, position + shift, out);
            }
            FrameItem::Text(text) => out.push((position, text)),
            _ => {}
        }
    }
}

/// The engine draws what does not fit outside the page, where no reader sees
/// it. That is never a PDF.
fn inside_the_pages(document: &PagedDocument) -> Result<(), RenderError> {
    for page in document.pages() {
        let (width, height) = (page.frame.width().to_pt(), page.frame.height().to_pt());
        let mut all = Vec::new();
        runs(&page.frame, Point::zero(), &mut all);
        let outside = all.iter().any(|(at, run)| {
            let (x, y) = (at.x.to_pt(), at.y.to_pt());
            x < -0.5 || x + run.width().to_pt() > width + 0.5 || y < 0.0 || y > height
        });
        if outside {
            return Err(RenderError::DoesNotFit(
                "Some text would be outside the page. Shorten a very long title, cell or name",
            ));
        }
    }
    Ok(())
}

fn compile(
    theme: &Theme,
    data: Value,
    stamp: &Stamp,
    standard: PdfStandard,
    maths: bool,
) -> Result<(Vec<u8>, usize), RenderError> {
    let date = Datetime::from_ymd_hms(
        i32::from(stamp.year),
        stamp.month,
        stamp.day,
        stamp.hour,
        stamp.minute,
        stamp.second,
    )
    .filter(|_| (1..=9999).contains(&stamp.year))
    .ok_or(RenderError::BadInput("The date is not a real date"))?;

    let first = export(&world(theme, data.clone(), maths), stamp, date, standard);
    if !lacks_glyph(&first) {
        return first;
    }
    // The maths font has characters that no other one has, such as `①`. It is
    // not there from the start, as that could change the bytes of a document
    // that prints without it.
    let again = if maths {
        first
    } else {
        export(&world(theme, data.clone(), true), stamp, date, standard)
    };
    if !lacks_glyph(&again) {
        return again;
    }
    let missing = missing_glyphs(theme, &data);
    if missing.is_empty() {
        again
    } else {
        Err(RenderError::NoGlyph(missing))
    }
}

/// Whether the engine stopped at a character that no font could show.
fn lacks_glyph(made: &Result<(Vec<u8>, usize), RenderError>) -> bool {
    matches!(made, Err(RenderError::Engine(why)) if why.contains("could not be displayed with"))
}

/// Every character of the strings in `value`.
fn printed(value: &Value, out: &mut Vec<char>) {
    match value {
        Value::Str(s) => out.extend(s.as_str().chars()),
        Value::Array(items) => items.iter().for_each(|v| printed(v, out)),
        Value::Dict(members) => members.iter().for_each(|(_, v)| printed(v, out)),
        _ => {}
    }
}

/// The most characters that are tried, and the most that are reported.
const MOST_TRIED: usize = 1000;
const MOST_MISSING: usize = 10;

/// The first characters of `data` that no font can show. A letter that is in no
/// font can still be built from its parts, so the engine sets each such
/// character in a paragraph of its own, and one layout tries them all.
fn missing_glyphs(theme: &Theme, data: &Value) -> Vec<char> {
    let mut all = Vec::new();
    printed(data, &mut all);
    let mut seen = BTreeSet::new();
    let fonts = world(theme, Value::None, true).fonts;
    let tried: Vec<char> = all
        .into_iter()
        .filter(|&c| !c.is_ascii() && c != MARK && seen.insert(c))
        .filter(|&c| {
            !fonts
                .iter()
                .any(|f| f.info().coverage.contains(u32::from(c)))
        })
        .take(MOST_TRIED)
        .collect();
    let names = [&theme.text_font, &theme.code_font, &theme.heading_font];
    let alone = list(tried.iter().map(|&c| text(c)));
    let mut world = world(theme, alone, true);
    world.main = Source::detached(format!(
        "#set text(font: (\"{}\", \"{}\", \"{}\"))\n#for c in sys.inputs.doc {{ c; parbreak() }}",
        names[0], names[1], names[2]
    ));
    let mut lacking = BTreeSet::new();
    if let Ok(document) = typst::compile::<PagedDocument>(&world).output {
        for page in document.pages() {
            let mut all = Vec::new();
            runs(&page.frame, Point::zero(), &mut all);
            for (_, run) in all {
                // Glyph 0 stands for a character that the font does not have.
                for glyph in run.glyphs.iter().filter(|g| g.id == 0) {
                    lacking.extend(run.text[glyph.range()].chars());
                }
            }
        }
    }
    comemo::evict(0);
    tried
        .into_iter()
        .filter(|c| lacking.contains(c))
        .take(MOST_MISSING)
        .collect()
}

fn export(
    world: &Memory,
    stamp: &Stamp,
    date: Datetime,
    standard: PdfStandard,
) -> Result<(Vec<u8>, usize), RenderError> {
    let result = typst::compile::<PagedDocument>(world)
        .output
        .map_err(|e| match messages(&e) {
            why if why.contains("tegas-wide-formula") => RenderError::DoesNotFit(
                "A formula is wider than the page. Write it as two or more formulas",
            ),
            why if why.contains("tegas-too-wide") => RenderError::DoesNotFit(
                "A table has too many columns for a page. Split it into smaller tables",
            ),
            why => RenderError::Engine(why),
        })
        .and_then(|document| {
            inside_the_pages(&document)?;
            let options = PdfOptions {
                ident: Smart::Custom(stamp.id.clone()),
                creator: Smart::Custom(Some("Tegas".to_string())),
                timestamp: Some(Timestamp::new_utc(date)),
                standards: PdfStandards::new(&[standard])
                    .map_err(|e| RenderError::Engine(e.message().to_string()))?,
                ..PdfOptions::default()
            };
            let pages = document.pages().len();
            typst_pdf::pdf(&document, &options)
                .map(|pdf| (pdf, pages))
                .map_err(|e| RenderError::Engine(messages(&e)))
        });
    // The engine keeps results between calls. Do not let them pile up.
    comemo::evict(0);
    result
}

fn document_data(
    report: &Report,
    theme: &Theme,
    attachments: &Attachments,
) -> Result<(Value, bool, bool), RenderError> {
    let model = model::build(report, theme)?;
    let mut size = Size::default();
    size.text(&model.title);
    for (key, value) in &model.meta {
        size.text(key);
        size.text(value);
    }
    size.blocks(&model.blocks);
    // Each line of the contents list is a piece.
    let lines = model.contents.as_ref().map_or(0, |c| c.lines.len());
    size.pieces = size.pieces.saturating_add(lines);
    size.check()?;
    let mut shown = BTreeSet::new();
    pictures(&model.blocks, &mut shown);
    let mut pixels = 0u64;
    for path in shown {
        pixels = pixels.saturating_add(model::image(path, attachments)?.1.pixels);
    }
    if pixels > MOST_PIXELS {
        return Err(RenderError::TooLarge(
            "Its pictures have more than 220 million pixels together. Make them smaller",
        ));
    }
    let (lang, region) = language(Some(&model.lang));
    let [title, shown, short] = titles(&model.title);
    let layout = theme.layout_for(&model.title, &model.meta);
    // Narrow cells need more places where a long word may break.
    let narrow = layout.facts != Facts::List || layout.title == Title::Side;
    let [font, mono, display, lay] = style(theme, layout)?;
    let mut data = dict([
        ("kind", text("document")),
        title,
        shown,
        short,
        ("lang", text(lang)),
        ("region", region),
        font,
        mono,
        display,
        lay,
        (
            "meta",
            list(model.meta.iter().map(|(k, v)| {
                let (label, most) = if narrow {
                    (breakable(k, 12), 12)
                } else {
                    (k.clone(), 40)
                };
                list([text(label), text(breakable(v, most))])
            })),
        ),
        ("blocks", blocks(&model.blocks, attachments, 0)?),
    ]);
    // Only a document with a contents list has the member.
    if let (Value::Dict(members), Some(list)) = (&mut data, &model.contents) {
        members.insert(Str::from("contents"), contents(list, 24));
    }
    Ok((data, model.maths, model.page_code))
}

/// The side of a QR code of version 4, in modules.
const MODULES: i32 = 33;

/// The dark modules of the QR code of `text`, as `(x, y, width)` runs along
/// its rows. Version 4, level Q and mask 0 are fixed, so that a page number
/// cannot change the size of the code.
fn qr(text: &str) -> Result<Value, RenderError> {
    let code = QrCode::encode_segments_advanced(
        &QrSegment::make_segments(text),
        QrCodeEcc::Quartile,
        Version::new(4),
        Version::new(4),
        Some(Mask::new(0)),
        false,
    )
    .map_err(|_| RenderError::DoesNotFit("A page code has room for 999 pages at most"))?;
    let number = |n: i32| Value::Int(i64::from(n));
    let mut runs = Vec::new();
    for y in 0..MODULES {
        let mut start = None;
        for x in 0..=MODULES {
            // Outside the code every module is light.
            match (code.get_module(x, y), start) {
                (true, None) => start = Some(x),
                (false, Some(from)) => {
                    runs.push(list([number(from), number(y), number(x - from)]));
                    start = None;
                }
                _ => {}
            }
        }
    }
    Ok(list(runs))
}

/// What the footer needs for a page code: the printed code and, for each page,
/// its QR code.
fn code_value(hash: &[u8; 32], pages: usize) -> Result<Value, RenderError> {
    if pages > 999 {
        return Err(RenderError::DoesNotFit(
            "A page code has room for 999 pages at most",
        ));
    }
    let all = (1..=pages)
        .map(|page| qr(&payload(hash, page, pages)))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(dict([
        ("text", text(printed_code(hash))),
        ("pages", list(all)),
    ]))
}

/// A tagged PDF/A-3b of a document that has no errors. The same input gives
/// the same bytes.
pub fn render_pdf(
    report: &Report,
    theme: &Theme,
    attachments: &Attachments,
    stamp: &Stamp,
) -> Result<Vec<u8>, RenderError> {
    let (mut data, maths, wanted) = document_data(report, theme, attachments)?;
    if !wanted {
        return Ok(compile(theme, data, stamp, STANDARD, maths)?.0);
    }
    // Never a PDF without the code that the document asks for.
    let Some(hash) = stamp.page_code else {
        return Err(RenderError::BadInput(
            "The document asks for a page code, but none could be made. Attach every file it names",
        ));
    };
    // Each QR code names the number of pages, so the first pass counts them.
    // The place of a code has a fixed size, so the second pass cannot differ.
    let with = |data: &mut Value, pages: usize| -> Result<(), RenderError> {
        if let Value::Dict(members) = data {
            members.insert(Str::from("code"), code_value(&hash, pages)?);
        }
        Ok(())
    };
    with(&mut data, 0)?;
    let (_, pages) = compile(theme, data.clone(), stamp, STANDARD, maths)?;
    with(&mut data, pages)?;
    let (pdf, again) = compile(theme, data, stamp, STANDARD, maths)?;
    if again != pages {
        return Err(RenderError::Engine(
            "the page code changed the number of pages".into(),
        ));
    }
    Ok(pdf)
}

/// Adds a signature page after the last page, as an incremental update. Every
/// byte of `pdf` stays where it was. `pdf` should come from [`render_pdf`].
///
/// The added page is not tagged.
pub fn append_signature_page(
    pdf: &[u8],
    page: &SignaturePage,
    theme: &Theme,
    stamp: &Stamp,
) -> Result<Vec<u8>, RenderError> {
    if page.title.is_empty() {
        return Err(RenderError::BadInput("The signature page needs a title"));
    }
    if page.rows.iter().any(|r| r.len() != page.columns.len()) {
        return Err(RenderError::BadInput(
            "Each row of the signature page needs one cell for each column",
        ));
    }
    let mut size = Size::default();
    let facts = page.facts.iter().flat_map(|(k, v)| [k, v]);
    for part in std::iter::once(&page.title)
        .chain(&page.intro)
        .chain(&page.columns)
        .chain(page.rows.iter().flatten())
        .chain(facts)
        .chain(&page.notes)
    {
        size.text(part);
    }
    size.check()?;
    let (lang, region) = language(Some(page.lang.as_deref().unwrap_or(theme.default_locale())));
    let strings = |all: &[String]| list(all.iter().map(|s| text(breakable(s, 40))));
    let [title, shown, short] = titles(&page.title);
    // The signature page has no layout choices.
    let [font, mono, display, lay] = style(theme, Layout::default())?;
    let data = dict([
        ("kind", text("signature")),
        title,
        shown,
        short,
        ("lang", text(lang)),
        ("region", region),
        font,
        mono,
        display,
        lay,
        ("intro", strings(&page.intro)),
        (
            "head",
            list(
                page.columns
                    .iter()
                    .map(|c| dict([("name", text(breakable(c, 24)))])),
            ),
        ),
        (
            "right",
            list(page.columns.iter().map(|_| Value::Bool(false))),
        ),
        (
            "rows",
            list(page.rows.iter().map(|row| {
                dict([
                    ("total", Value::Bool(false)),
                    ("long", Value::Bool(long(row.iter().map(String::as_str)))),
                    (
                        "cells",
                        list(row.iter().map(|c| list([text(breakable(c, 32))]))),
                    ),
                ])
            })),
        ),
        (
            "facts",
            list(
                page.facts
                    .iter()
                    .map(|(k, v)| list([text(k.clone()), text(breakable(v, 40))])),
            ),
        ),
        ("notes", strings(&page.notes)),
    ]);
    let (extra, _) = compile(theme, data, stamp, STANDARD, false)?;
    append(pdf, &extra).map_err(RenderError::Pdf)
}

/// The largest a packed object or cross-reference stream may become when a PDF
/// of this engine is read. The reader's own limit is four times this.
pub const MAX_PDF_STREAM: usize = 64 * 1024 * 1024;

/// Adds the pages of `extra` to `base` without changing its bytes.
fn append(base: &[u8], extra: &[u8]) -> Result<Vec<u8>, String> {
    use lopdf::{Document, IncrementalDocument, LoadOptions, Object};
    let fail = |e: lopdf::Error| e.to_string();
    if !base.starts_with(b"%PDF-") {
        return Err("this is not a PDF".into());
    }
    let limit = || LoadOptions::with_max_decompressed_size(MAX_PDF_STREAM);
    let previous = Document::load_mem_with_options(base, limit()).map_err(fail)?;
    if previous.is_encrypted() {
        return Err("it is encrypted".into());
    }
    let mut add = Document::load_mem_with_options(extra, limit()).map_err(fail)?;
    if previous
        .max_id
        .checked_add(add.max_id)
        .is_none_or(|n| n > i32::MAX as u32)
    {
        return Err("it has too many objects".into());
    }
    add.renumber_objects_with(previous.max_id + 1);
    let pages_id = previous
        .catalog()
        .and_then(|c| c.get(b"Pages"))
        .and_then(Object::as_reference)
        .map_err(fail)?;
    let new_pages: Vec<_> = add.get_pages().into_values().collect();
    let identifier = previous
        .trailer
        .get(b"ID")
        .and_then(Object::as_array)
        .ok()
        .and_then(|a| a.first().cloned());

    let mut update = IncrementalDocument::create_from(base.to_vec(), previous);
    update
        .opt_clone_object_to_new_document(pages_id)
        .map_err(fail)?;
    let target = &mut update.new_document;
    for (id, object) in &add.objects {
        target.set_object(*id, object.clone());
    }
    for id in &new_pages {
        let page = target
            .get_object_mut(*id)
            .and_then(Object::as_dict_mut)
            .map_err(fail)?;
        page.set("Parent", pages_id);
        // The new page is not in the old structure tree.
        page.remove(b"StructParents");
    }
    let pages = target
        .get_object_mut(pages_id)
        .and_then(Object::as_dict_mut)
        .map_err(fail)?;
    let count = pages.get(b"Count").and_then(Object::as_i64).map_err(fail)?;
    let count = count
        .checked_add(new_pages.len() as i64)
        .ok_or("the page count is wrong")?;
    pages.set("Count", count);
    pages
        .get_mut(b"Kids")
        .and_then(Object::as_array_mut)
        .map_err(fail)?
        .extend(new_pages.iter().map(|id| Object::Reference(*id)));
    target.max_id = add.max_id;
    // The second half of the file id changes with an update.
    if let Some(first) = identifier {
        let changed = Sha256::digest(extra)[..16].to_vec();
        target.trailer.set(
            "ID",
            vec![
                first,
                Object::String(changed, lopdf::StringFormat::Hexadecimal),
            ],
        );
    }

    let mut out = Vec::new();
    update.save_to(&mut out).map_err(|e| e.to_string())?;
    if !out.starts_with(base) {
        return Err("the earlier bytes would change".into());
    }
    Ok(out)
}

#[cfg(test)]
#[path = "pdf_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "style_tests.rs"]
mod style_tests;
