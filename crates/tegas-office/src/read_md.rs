//! Reading what a Markdown file (GFM) shows, as the blocks of a draft. Nothing
//! is run or fetched: HTML, pictures and addresses are only text.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;

use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use tegas_core::math;
use tegas_core::profile::Profile;
use tegas_core::value::{self, TypeName};

use crate::draft::clean;
use crate::limits::{note, too_much, MAX_GRID, MAX_TEXT_BYTES};
use crate::read_docx::{push_note, Block, Cell, Docx, Kind, Run};
use crate::OfficeError;

/// The widest table that a draft takes.
const MAX_COLUMNS: usize = 200;

#[derive(Default)]
struct Read {
    /// The line of the list item that is open.
    line: usize,
    out: Docx,
    /// The runs of the block that is being read.
    runs: Vec<Run>,
    bold: usize,
    italic: usize,
    struck: usize,
    link: Option<Rc<str>>,
    /// The open link has text, or what it loses is already said.
    link_used: bool,
    /// The number of the next item of each open list, for numbered ones.
    lists: Vec<Option<u64>>,
    /// The open item has not had its first paragraph.
    marker: bool,
    heading: Option<HeadingLevel>,
    /// The language and text of an open code block.
    code: Option<(String, String)>,
    /// The path and description of an open picture.
    picture: Option<(String, String)>,
    /// A picture that may be alone in its paragraph: its path in the draft,
    /// description and address.
    alone: Option<(String, String, String)>,
    /// Each path of the draft, and the address that it stands for.
    paths: HashMap<String, String>,
    /// The pictures of the draft whose address starts with `../`.
    outside: usize,
    /// The title that the metadata gives.
    title: Option<String>,
    /// The Pandoc marks that were left out.
    marks: usize,
    rows: Vec<Vec<Cell>>,
    cells: usize,
    /// The bytes of link addresses, each use counted.
    linked: usize,
    /// The `$$` formulas of the open paragraph or cell.
    display: Vec<String>,
    /// The open pictures inside the description of a picture.
    inner_pictures: usize,
    /// The labels of the links and pictures, to find unused definitions.
    labels: Vec<String>,
    /// The open quotes.
    quotes: Vec<Quote>,
    /// The quotes of the open list, which follow it.
    after_list: Vec<Block>,
}

struct Quote {
    /// The number of blocks before it.
    start: usize,
    /// The list around it, set aside while it is read.
    lists: Vec<Option<u64>>,
    marker: bool,
}

/// `%20` and its kind, as they are in the address of a picture.
fn percent_decoded(path: &str) -> String {
    let mut out = Vec::new();
    let mut rest = path.as_bytes();
    while let Some((&first, tail)) = rest.split_first() {
        let hex = |b: u8| char::from(b).to_digit(16);
        match (first, tail) {
            (b'%', [a, b, after @ ..]) if hex(*a).is_some() && hex(*b).is_some() => {
                out.push((hex(*a).unwrap_or(0) * 16 + hex(*b).unwrap_or(0)) as u8);
                rest = after;
            }
            _ => {
                out.push(first);
                rest = tail;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| path.to_string())
}

impl Read {
    fn odd(&mut self, what: &str) {
        if !self.out.odd.iter().any(|o| o == what) {
            note(&mut self.out.odd, what);
        }
    }

    /// Adds text with the marks that are open, and joins it to the run before
    /// when they are the same.
    fn run(&mut self, text: &str, code: bool, math: Option<bool>) {
        if let Some((_, alt)) = &mut self.picture {
            alt.push_str(text);
            return;
        }
        self.link_used |= !text.trim().is_empty();
        self.text_beside_picture(text);
        let run = Run {
            text: String::new(),
            bold: self.bold > 0,
            italic: self.italic > 0,
            struck: self.struck > 0,
            code,
            hidden: false,
            link: self.link.clone(),
            math,
        };
        match self.runs.last_mut() {
            Some(last)
                if !code
                    && math.is_none()
                    && !last.code
                    && last.math.is_none()
                    && (last.bold, last.italic, last.struck)
                        == (run.bold, run.italic, run.struck)
                    && last.link == run.link =>
            {
                last.text.push_str(text);
            }
            _ => self.runs.push(Run {
                text: text.to_string(),
                ..run
            }),
        }
    }

    /// A picture with text beside it cannot be a block, so only its words stay.
    fn text_beside_picture(&mut self, text: &str) {
        if !text.trim().is_empty() {
            if let Some((_, alt, address)) = self.alone.take() {
                self.odd(&format!("a picture inside text: {address}"));
                self.run(&alt, false, None);
            }
        }
    }

    /// A formula, if the maths subset can say it. Otherwise the draft keeps it
    /// as code and says so.
    fn formula(&mut self, latex: &str, block: bool) {
        // GitHub writes `$`x`$`.
        let latex = latex
            .strip_prefix('`')
            .and_then(|l| l.strip_suffix('`'))
            .unwrap_or(latex);
        let latex = latex.split(['\n', '\r']).collect::<Vec<_>>().join(" ");
        let latex = latex.trim();
        // A backtick would close the code span that holds a formula.
        if latex.contains('`') {
            self.odd("a formula with a backtick is kept as text");
            let mark = if block { "$$" } else { "$" };
            self.run(&format!("{mark}{latex}{mark}"), false, None);
            return;
        }
        self.run(latex, false, Some(block));
    }

    /// A tag inside a line. The text on both sides must not become one word.
    fn inline_html(&mut self, tag: &str) {
        if tag.starts_with("<!--") {
            self.html(tag);
            return;
        }
        let name: String = tag
            .trim_start_matches(['<', '/'])
            .chars()
            .take_while(char::is_ascii_alphanumeric)
            .collect();
        if name.eq_ignore_ascii_case("br") {
            if tag.contains('=') {
                self.html(tag);
            }
            self.run(" ", false, None);
        } else {
            self.odd("an HTML tag inside a line is kept as text");
            self.run(tag, false, None);
        }
    }

    /// HTML that is left out, quoted so that no word of it is lost.
    fn html(&mut self, html: &str) {
        let html = html.split_whitespace().collect::<Vec<_>>().join(" ");
        if !html.is_empty() {
            self.odd(&format!("HTML: {html}"));
        }
    }

    /// Asks for a check of each `$$` formula that could be money or a name.
    /// Called when the whole paragraph or cell has been read.
    fn check_display(&mut self) {
        let texts = self.runs.iter().filter(|r| !r.text.trim().is_empty());
        let alone = texts.count() <= 1;
        for latex in std::mem::take(&mut self.display) {
            let unsure = !latex.contains(char::is_alphanumeric)
                || two_letters(&latex)
                || !alone && !latex.starts_with(char::is_alphabetic);
            if unsure && !command(&latex) {
                let check = format!("Check a formula between double dollar signs: $${latex}$$");
                note(&mut self.out.checks, &check);
            }
        }
    }

    /// Ends the runs that are open as a paragraph, heading or nothing.
    fn flush(&mut self) {
        self.check_display();
        let mut runs = std::mem::take(&mut self.runs);
        self.marks += unmark(&mut runs, self.heading.is_some());
        if let Some((path, alt, address)) = self.alone.take() {
            self.outside += usize::from(address.starts_with("../"));
            self.paths.insert(path.clone(), address);
            self.out.blocks.push(Block::Picture { alt, path });
        }
        if runs.iter().all(|r| r.text.trim().is_empty()) {
            return;
        }
        let kind = match self.heading {
            // The first `#` is the title.
            Some(HeadingLevel::H1) => Kind::Title,
            Some(level) => Kind::Heading(level as usize - 1),
            None => match (self.lists.len().checked_sub(1), self.lists.last()) {
                (Some(level), Some(number)) if self.marker => match number {
                    Some(n) => {
                        Kind::Number(level, u32::try_from(*n).unwrap_or(u32::MAX), self.line)
                    }
                    None => Kind::Bullet(level),
                },
                (Some(level), _) => Kind::Continue(level + 1),
                _ => Kind::Text,
            },
        };
        self.marker = false;
        self.out.blocks.push(Block::Paragraph(kind, runs));
    }

    fn code_block(&mut self, language: String, text: String) {
        // Pandoc writes HTML that it must keep in such a block.
        if language == "{=html}" {
            self.html(&text);
            return;
        }
        if !self.lists.is_empty() {
            self.odd("the place of a code block inside a list; it follows the list");
        }
        if language == "math" {
            let latex = text.split(['\n', '\r']).collect::<Vec<_>>().join(" ");
            let latex = latex.trim();
            if !latex.contains('`') && math::parse(latex, true).is_ok() {
                self.run(latex, false, Some(true));
                self.flush();
                return;
            }
            self.odd("a `math` block that is not in the maths subset is kept as code");
        }
        // The format writes the name in lower case.
        let lower = language.to_ascii_lowercase();
        let fits = lower.len() <= 32
            && lower
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "-+.#".contains(c));
        let language = if fits {
            lower
        } else {
            self.odd(&format!(
                "the name of the language of a code block: {language}"
            ));
            String::new()
        };
        self.out.blocks.push(Block::Code { language, text });
    }

    /// A quote becomes a note. In a list it follows the list, and in another
    /// quote it follows that note.
    fn end_quote(&mut self) {
        self.flush();
        let Some(quote) = self.quotes.pop() else {
            return;
        };
        let inner = self
            .out
            .blocks
            .split_off(quote.start.min(self.out.blocks.len()));
        let in_list = !quote.lists.is_empty();
        self.lists = quote.lists;
        self.marker = quote.marker;
        // The notes of the quotes inside are set apart already, and no note
        // holds a note.
        let mut made = Vec::new();
        push_note(&mut made, inner, &mut self.out.odd);
        if in_list {
            self.odd("a quote inside a list; it follows the list");
            self.after_list.append(&mut made);
        } else {
            self.out.blocks.append(&mut made);
        }
    }

    fn start(&mut self, tag: Tag) -> Result<(), OfficeError> {
        match tag {
            Tag::Paragraph => {}
            Tag::Heading { level, .. } => {
                self.flush();
                self.heading = Some(level);
            }
            Tag::Emphasis => self.italic += 1,
            Tag::Strong => self.bold += 1,
            Tag::Strikethrough => self.struck += 1,
            Tag::Link {
                dest_url,
                title,
                id,
                ..
            } => {
                self.labels.push(id.to_string());
                self.linked += dest_url.len() + title.len();
                if self.linked > MAX_TEXT_BYTES {
                    return Err(too_much("much link text"));
                }
                if !title.is_empty() {
                    self.odd(&format!("the title of a link: {title}"));
                }
                self.link = Some(Rc::from(&*dest_url));
                self.link_used = false;
            }
            Tag::Image {
                dest_url,
                title,
                id,
                ..
            } => {
                self.labels.push(id.to_string());
                self.linked += dest_url.len() + title.len();
                if self.linked > MAX_TEXT_BYTES {
                    return Err(too_much("much link text"));
                }
                if !title.is_empty() {
                    self.odd(&format!("the title of a picture: {title}"));
                }
                if self.picture.is_some() {
                    self.inner_pictures += 1;
                    self.odd(&format!(
                        "a picture in the description of a picture: {dest_url}"
                    ));
                } else {
                    self.picture = Some((dest_url.to_string(), String::new()));
                }
            }
            Tag::List(number) => {
                self.flush();
                self.marker = false;
                self.lists.push(number);
            }
            Tag::Item => self.marker = true,
            Tag::CodeBlock(kind) => {
                self.flush();
                let language = match kind {
                    CodeBlockKind::Fenced(info) => {
                        let mut words = info.split_whitespace();
                        let language = words.next().unwrap_or_default().to_string();
                        let rest = words.collect::<Vec<_>>().join(" ");
                        if !rest.is_empty() {
                            self.odd(&format!(
                                "the rest of the line that opens a code block: {rest}"
                            ));
                        }
                        language
                    }
                    CodeBlockKind::Indented => String::new(),
                };
                self.code = Some((language, String::new()));
            }
            Tag::Table(columns) => {
                self.flush();
                if columns.len() > MAX_COLUMNS {
                    return Err(too_much("many columns in a table"));
                }
                self.rows.clear();
            }
            Tag::TableHead | Tag::TableRow => self.rows.push(Vec::new()),
            Tag::TableCell => {
                self.cells += 1;
                if self.cells > MAX_GRID {
                    return Err(too_much("many table cells"));
                }
                self.runs.clear();
            }
            Tag::BlockQuote(_) => {
                self.flush();
                let quote = Quote {
                    start: self.out.blocks.len(),
                    lists: std::mem::take(&mut self.lists),
                    marker: std::mem::take(&mut self.marker),
                };
                self.quotes.push(quote);
            }
            Tag::HtmlBlock => self.flush(),
            // Not turned on.
            _ => {}
        }
        Ok(())
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Paragraph => self.flush(),
            TagEnd::Heading(_) => {
                self.flush();
                self.heading = None;
            }
            TagEnd::Emphasis => self.italic = self.italic.saturating_sub(1),
            TagEnd::Strong => self.bold = self.bold.saturating_sub(1),
            TagEnd::Strikethrough => self.struck = self.struck.saturating_sub(1),
            TagEnd::Link => {
                if let Some(link) = self.link.take() {
                    if !self.link_used {
                        self.odd(&format!("a link with no text: {link}"));
                    }
                }
            }
            TagEnd::Image => {
                if self.inner_pictures > 0 {
                    self.inner_pictures -= 1;
                    return;
                }
                let Some((dest, alt)) = self.picture.take() else {
                    return;
                };
                let address = percent_decoded(&dest);
                let mut path = address.as_str();
                while let Some(rest) = path.strip_prefix("../") {
                    path = rest;
                }
                let path = path.to_string();
                let usable = value::check(TypeName::Evidence, &path, None).is_some()
                    && self.paths.get(&path).is_none_or(|other| *other == address);
                let beside_text = self.runs.iter().any(|r| !r.text.trim().is_empty());
                if usable && !beside_text && self.alone.is_none() {
                    if let Some(link) = self.link.clone() {
                        self.odd(&format!("the link of a picture: {link}"));
                        self.link_used = true;
                    }
                    self.alone = Some((path, alt, address));
                } else {
                    self.odd(&format!("a picture: {dest}"));
                    self.run(&alt, false, None);
                }
            }
            TagEnd::List(_) => {
                self.flush();
                self.lists.pop();
                self.marker = false;
                if self.lists.is_empty() {
                    self.out.blocks.append(&mut self.after_list);
                }
            }
            TagEnd::BlockQuote(_) => self.end_quote(),
            TagEnd::Item => {
                self.flush();
                if let Some(Some(n)) = self.lists.last_mut() {
                    *n = n.saturating_add(1);
                }
                self.marker = false;
            }
            TagEnd::CodeBlock => {
                if let Some((language, mut text)) = self.code.take() {
                    if text.ends_with('\n') {
                        text.pop();
                    }
                    self.code_block(language, text);
                }
            }
            TagEnd::TableCell => {
                if let Some((_, alt, address)) = self.alone.take() {
                    self.odd(&format!("a picture in a table: {address}"));
                    self.run(&alt, false, None);
                }
                self.check_display();
                let mut runs = std::mem::take(&mut self.runs);
                self.marks += unmark(&mut runs, false);
                if let Some(row) = self.rows.last_mut() {
                    row.push(Cell {
                        runs,
                        merged: false,
                    });
                }
            }
            TagEnd::Table => {
                let rows = std::mem::take(&mut self.rows);
                self.out.blocks.push(Block::Table {
                    rows,
                    header: true,
                    fields: false,
                });
            }
            _ => {}
        }
    }
}

/// Whether the text has a LaTeX command, such as `\sin`.
fn command(latex: &str) -> bool {
    let after = latex.split('\\').skip(1);
    after
        .into_iter()
        .any(|p| p.starts_with(char::is_alphabetic))
}

/// Whether two letters stand side by side, as in a word.
fn two_letters(latex: &str) -> bool {
    let next = latex.chars().skip(1);
    latex
        .chars()
        .zip(next)
        .any(|(a, b)| a.is_alphabetic() && b.is_alphabetic())
}

/// The note for a `$…$` that could be money or a name. It is surely a formula
/// only in the form $`x`$, with a command, or when it starts with a letter, has
/// no two letters side by side, no operator at the end and no letter right after
/// it.
fn dollar_check(latex: &str, letter_after: bool) -> Option<String> {
    let github = latex.len() > 1 && latex.starts_with('`') && latex.ends_with('`');
    let words = two_letters(latex);
    // After ^ or _ the sign is an index, as in x^+.
    let open = latex
        .strip_suffix(['/', '-', '+', '=', '*', ',', ':', '<', '>'])
        .is_some_and(|before| !before.ends_with(['^', '_']));
    let surely = latex.starts_with(char::is_alphabetic) && !words && !open && !letter_after;
    if github || command(latex) || surely {
        None
    } else if words {
        Some(format!(
            "Check a formula between dollar signs that has words: {latex} (the file has ${latex}$)"
        ))
    } else {
        Some(format!(
            "Check a formula between dollar signs, it may be money or a name: ${latex}$"
        ))
    }
}

/// Whether the text between braces is Pandoc marks: each word is `.name`,
/// `#name` or `name=value`.
fn marks(inner: &str) -> bool {
    let mut words = Vec::new();
    let (mut start, mut quote) = (0, None);
    for (i, c) in inner.char_indices() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c.is_whitespace() => {
                words.push(&inner[start..i]);
                start = i + c.len_utf8();
            }
            None => {}
        }
    }
    words.push(&inner[start..]);
    words.retain(|w| !w.is_empty());
    let name =
        |n: &str| !n.is_empty() && n.chars().all(|c| c.is_alphanumeric() || "-_:".contains(c));
    quote.is_none()
        && !words.is_empty()
        && words.iter().all(|w| match w.strip_prefix(['.', '#']) {
            Some(rest) => !rest.is_empty(),
            None => w.split_once('=').is_some_and(|(n, _)| name(n)),
        })
}

/// The length of the `{marks}` at the start of the text.
fn braces(text: &str) -> Option<usize> {
    let mut quote = None;
    for (i, c) in text.strip_prefix('{')?.char_indices() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == '{' => return None,
            None if c == '}' => return marks(&text[1..i + 1]).then_some(i + 2),
            None => {}
        }
    }
    None
}

/// Removes `[`...`]{marks}` around a text, and the marks at the end of a
/// heading. Code and formulas are not looked at. Gives the number removed.
fn unmark(runs: &mut Vec<Run>, heading: bool) -> usize {
    let plain = |r: &Run| !r.code && r.math.is_none();
    let mut open = Vec::new();
    let mut cuts = Vec::new();
    let mut found = 0;
    for (n, run) in runs.iter().enumerate().filter(|r| plain(r.1)) {
        // What stands inside marks is removed with them.
        let mut skip = 0;
        for (i, c) in run.text.char_indices() {
            if i < skip {
                continue;
            } else if c == '[' {
                open.push((n, i));
            } else if c == ']' {
                if let (Some((m, at)), Some(length)) = (open.pop(), braces(&run.text[i + 1..])) {
                    cuts.push((m, at..at + 1));
                    cuts.push((n, i..i + 1 + length));
                    skip = i + 1 + length;
                    found += 1;
                }
            }
        }
    }
    // Each text is built once from what stays between its cuts.
    cuts.sort_by_key(|c| (c.0, c.1.start));
    for of_one in cuts.chunk_by(|a, b| a.0 == b.0) {
        let text = &mut runs[of_one[0].0].text;
        let mut kept = String::with_capacity(text.len());
        let mut from = 0;
        for (_, cut) in of_one {
            kept.push_str(&text[from..cut.start]);
            from = cut.end;
        }
        kept.push_str(&text[from..]);
        *text = kept;
    }
    if heading {
        let before_space = runs.len() > 1 && runs[runs.len() - 2].text.ends_with(' ');
        if let Some(last) = runs.last_mut().filter(|r| plain(r)) {
            let text = last.text.trim_end();
            let at = text.rfind('{').filter(|&i| {
                braces(&text[i..]) == Some(text.len() - i)
                    && (text[..i].ends_with(char::is_whitespace) || i == 0 && before_space)
            });
            if let Some(at) = at {
                let keep = text[..at].trim_end().len();
                last.text.truncate(keep);
                found += 1;
            }
        }
    }
    runs.retain(|r| !r.text.is_empty());
    found
}

/// What a line that only opens or closes a `:::` block of Pandoc says after
/// the colons. It is empty for a line that closes one.
fn div_line(line: &str) -> Option<&str> {
    let text = line.trim_start_matches(' ');
    let rest = text.trim_start_matches(':');
    if line.len() - text.len() > 3 || text.len() - rest.len() < 3 {
        return None;
    }
    let rest = rest.trim().trim_end_matches(':').trim_end();
    let fits = braces(rest) == Some(rest.len())
        || rest
            .chars()
            .all(|c| c.is_alphanumeric() || c == '-' || c == '_');
    fits.then_some(rest)
}

/// The kind of note that the marks of a `:::` block name, as Pandoc and Quarto
/// write it: `note`, `{.note}` or `{.callout-note}`.
fn note_kind(marks: &str) -> Option<&str> {
    marks
        .trim_matches(['{', '}'])
        .split_whitespace()
        .map(|word| word.trim_start_matches('.'))
        .map(|word| word.strip_prefix("callout-").unwrap_or(word))
        .find(|word| matches!(*word, "note" | "tip" | "important" | "warning" | "caution"))
}

/// The text without its `:::` lines.
struct Divs {
    text: String,
    /// The lines that were left out and made no note.
    left_out: usize,
    /// The kind of each block that became a quote.
    notes: Vec<String>,
}

/// The text with an empty line for each `:::` line outside code, which also ends
/// a table before it. A block at the left edge that is a note becomes a quote.
fn without_div_lines(text: &str, options: Options) -> Divs {
    // The parser says where code is. Ranges of code do not overlap.
    let code: Vec<Range<usize>> = Parser::new_ext(text, options)
        .into_offset_iter()
        .filter(|(event, _)| matches!(event, Event::Code(_) | Event::Start(Tag::CodeBlock(_))))
        .map(|(_, at)| at)
        .collect();
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let mut divs = HashSet::new();
    let mut open = Vec::new();
    // The first and last line of each note that is in no other note.
    let mut quotes: Vec<(usize, usize, &str)> = Vec::new();
    let (mut start, mut next) = (0, 0);
    for (i, line) in lines.iter().enumerate() {
        let body = line.trim_end_matches(['\n', '\r']);
        let at = start + body.len() - body.trim_start_matches(' ').len();
        while code.get(next).is_some_and(|r| r.end <= at) {
            next += 1;
        }
        start += line.len();
        let Some(marks) = div_line(body) else {
            continue;
        };
        if code.get(next).is_some_and(|r| r.start <= at) {
            continue;
        }
        divs.insert(i);
        if !marks.is_empty() {
            open.push((i, note_kind(marks).filter(|_| body.starts_with(':'))));
        } else if let Some((first, Some(kind))) = open.pop() {
            while quotes.last().is_some_and(|q| q.0 > first) {
                quotes.pop();
            }
            quotes.push((first, i, kind));
        }
    }
    let mut out = String::new();
    let mut quoted = quotes.iter().peekable();
    for (i, line) in lines.iter().enumerate() {
        while quoted.next_if(|q| q.1 <= i).is_some() {}
        if quoted.peek().is_some_and(|q| q.0 < i) {
            out.push_str("> ");
        }
        if divs.contains(&i) {
            out.push_str(&line[line.trim_end_matches(['\n', '\r']).len()..]);
        } else {
            out.push_str(line);
        }
    }
    Divs {
        text: out,
        left_out: divs.len() - 2 * quotes.len(),
        notes: quotes.iter().map(|q| q.2.to_string()).collect(),
    }
}

/// `key: value` on one line at the top level, without the quotes around the
/// value. A list, a map, a block text and other forms of YAML are not read.
fn simple_line(line: &str) -> Option<(&str, &str)> {
    let (key, value) = line.split_once(": ")?;
    if key.starts_with('#') || key.contains(char::is_whitespace) {
        return None;
    }
    let value = value.trim();
    if let Some(quote) = value.chars().next().filter(|&c| c == '"' || c == '\'') {
        let inner = value[1..].strip_suffix(quote)?;
        return (!inner.contains([quote, '\\'])).then_some((key, inner));
    }
    let other = value.starts_with(['[', '{', '|', '>', '&', '*', '!', '#'])
        || value.contains(" #")
        || matches!(value, "" | "~" | "null");
    (!other).then_some((key, value))
}

impl Read {
    /// Puts one value of the metadata into the draft, if it has a place there.
    fn metadata_value(&mut self, key: &str, value: &str, profile: &Profile) -> bool {
        let value = clean(value).trim().to_string();
        if value.is_empty() || key.len() + 2 + value.chars().count() > tegas_core::MAX_LINE {
            return false;
        }
        if key == "title" {
            self.title = Some(value);
        } else if key == "lang" {
            if value::check(TypeName::Language, &value, None).is_none() {
                return false;
            }
            self.out.lang = Some(value);
        } else {
            // A key that the profile does not have is an error in a document.
            let fits = profile.fields.get(key).is_some_and(|(name, list)| {
                let words = list.as_ref().and_then(|l| profile.enums.get(l));
                TypeName::from_name(name)
                    .is_some_and(|ty| value::check(ty, &value, words.map(Vec::as_slice)).is_some())
            });
            if !fits {
                return false;
            }
            self.out.fields.push((key.to_string(), value));
        }
        true
    }

    /// Takes the values that the draft can hold, and says the other lines.
    /// `lines` are those between the two fences.
    fn metadata(&mut self, lines: &[&str], profile: &Profile) {
        let mut keys: HashMap<&str, usize> = HashMap::new();
        for line in lines.iter().filter(|l| !l.starts_with([' ', '\t'])) {
            if let Some((key, _)) = line.split_once(':') {
                *keys.entry(key).or_default() += 1;
            }
        }
        let mut left = Vec::new();
        for (i, line) in lines.iter().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            // An indented line after it would be a part of the value.
            let goes_on = lines[i + 1..]
                .iter()
                .find(|l| !l.trim().is_empty())
                .is_some_and(|l| l.starts_with([' ', '\t']));
            let used = simple_line(line).is_some_and(|(key, value)| {
                !goes_on && keys.get(key) == Some(&1) && self.metadata_value(key, value, profile)
            });
            if !used {
                left.push(line.trim());
            }
        }
        if left.is_empty() {
            return;
        }
        let first = lines.iter().find(|line| !line.trim().is_empty());
        let first: String = first.map_or("", |l| l.trim()).chars().take(80).collect();
        self.odd(&format!(
            "the metadata at the top ({} lines, the first is `{first}`)",
            lines.len()
        ));
        for line in left {
            self.odd(&format!("a line of the metadata: {line}"));
        }
    }

    /// The title of the metadata goes first. A first `#` heading with the same
    /// text would only say it again.
    fn put_title(&mut self) {
        let Some(title) = self.title.take() else {
            return;
        };
        let words = |t: &str| clean(t).split_whitespace().collect::<Vec<_>>().join(" ");
        let blocks = &mut self.out.blocks;
        let heading = blocks
            .iter()
            .position(|b| matches!(b, Block::Paragraph(Kind::Title, _)));
        if let Some(at) = heading {
            let same = matches!(&blocks[at], Block::Paragraph(_, runs)
                if runs.iter().all(|r| r.link.is_none() && r.math.is_none())
                    && words(&runs.iter().map(|r| r.text.as_str()).collect::<String>())
                        == words(&title));
            if same {
                blocks.remove(at);
            }
        }
        let run = Run {
            text: title,
            ..Run::default()
        };
        blocks.insert(0, Block::Paragraph(Kind::Title, vec![run]));
    }

    /// The draft has one title, so a later `#` heading is a chapter. The headings
    /// from there on move one level down, to stay under their chapter.
    fn lower_chapters(&mut self) {
        let mut titles = 0;
        for block in &mut self.out.blocks {
            let Block::Paragraph(kind, _) = block else {
                continue;
            };
            match kind {
                Kind::Title => {
                    titles += 1;
                    if titles > 1 {
                        *kind = Kind::Heading(1);
                    }
                }
                Kind::Heading(level) if titles > 1 => *level += 1,
                _ => {}
            }
        }
    }

    /// The notes about what was done to the whole file.
    fn count_changes(&mut self) {
        let checks = &mut self.out.checks;
        match self.marks {
            0 => {}
            1 => note(checks, "1 Pandoc mark was left out. Its text was kept"),
            n => note(
                checks,
                &format!("{n} Pandoc marks were left out. Their text was kept"),
            ),
        }
        match self.outside {
            0 => {}
            1 => note(checks, "1 picture is outside the folder of the file. Its path was written without ../"),
            n => note(
                checks,
                &format!("{n} pictures are outside the folder of the file. Their paths were written without ../"),
            ),
        }
    }
}

/// Notes the link definitions that no link uses, which show nothing. `spans`
/// are those of the parser, `used` the starts of those a link took, and `shown`
/// is the text that is code, HTML or part of the draft.
fn unused_definitions(
    read: &mut Read,
    text: &str,
    mut spans: Vec<Range<usize>>,
    used: &HashSet<usize>,
    mut shown: Vec<Range<usize>>,
) {
    let quote = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
    let what = "a link definition that nothing uses";
    spans.sort_by_key(|s| s.start);
    for span in spans.iter().filter(|s| !used.contains(&s.start)) {
        read.odd(&format!("{what}: {}", quote(&text[span.clone()])));
    }
    // The parser keeps only the first definition of a label.
    shown.append(&mut spans);
    shown.sort_by_key(|s| s.start);
    // The furthest end of the ranges that start before the end of the line.
    let (mut next_range, mut reached) = (0, 0);
    let mut start = 0;
    let mut lines = text.split_inclusive('\n').peekable();
    while let Some(line) = lines.next() {
        let at = start..start + line.len();
        start = at.end;
        let marks = |c: char| c.is_ascii_digit() || " \t>-*+.)".contains(c);
        let line = line.trim_start_matches(marks).trim_end();
        while let Some(range) = shown.get(next_range).filter(|r| r.start < at.end) {
            reached = reached.max(range.end);
            next_range += 1;
        }
        if reached <= at.start && line.starts_with('[') && line.contains("]:") {
            // The address can be on the next line.
            let next = lines.peek().filter(|_| line.ends_with("]:"));
            let next = next.map_or("", |l| l.trim());
            read.odd(&format!("{what}: {}", quote(&format!("{line} {next}"))));
        }
    }
}

/// The text after the metadata at the very top, if it has some. The parser
/// would also take two rules in the body for metadata, and drop what is between.
fn after_metadata(text: &str) -> Option<&str> {
    let mut lines = text.split_inclusive('\n');
    let first = lines.next()?;
    if first.trim_end() != "---" || lines.clone().next()?.trim().is_empty() {
        return None;
    }
    // A rule can also start a file, so the block must look like YAML: its first
    // line that is not a comment is `key:`.
    let key = lines
        .clone()
        .map(str::trim_end)
        .find(|line| !line.is_empty() && !line.starts_with('#'))?;
    let (key, value) = key.split_once(':')?;
    if key.is_empty()
        || key.contains(char::is_whitespace)
        || !(value.is_empty() || value.starts_with(' '))
    {
        return None;
    }
    let mut length = first.len();
    for line in lines {
        length += line.len();
        if matches!(line.trim_end(), "---" | "...") {
            return Some(&text[length..]);
        }
    }
    None
}

pub(crate) fn read(bytes: &[u8], profile: &Profile) -> Result<Docx, OfficeError> {
    if bytes.len() > tegas_core::MAX_BYTES {
        return Err(OfficeError::new("The file is too large"));
    }
    let text =
        std::str::from_utf8(bytes).map_err(|_| OfficeError::new("The file is not UTF-8 text"))?;
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_MATH;
    let mut read = Read::default();
    // The line of the file where the text to read starts.
    let mut line = 1;
    let text = match after_metadata(text) {
        Some(body) => {
            line += text[..text.len() - body.len()].matches('\n').count();
            // Without the two fences.
            let lines: Vec<&str> = text[..text.len() - body.len()].lines().collect();
            read.metadata(&lines[1..lines.len() - 1], profile);
            body
        }
        None => text,
    };
    let divs = without_div_lines(text, options);
    let text = divs.text.as_str();
    read.marks = divs.left_out;
    // A plain note says what it is by its look.
    for kind in divs.notes.iter().filter(|kind| *kind != "note") {
        read.odd(&format!("the kind of a note: {kind}"));
    }
    let mut events = Parser::new_ext(text, options).into_offset_iter();
    // Code, HTML and the text that is read. A definition is none of these.
    let mut shown = Vec::new();
    // Where the last cell of the open table row ends.
    let mut cell_end = 0;
    // Up to where the lines are counted.
    let mut counted = 0;
    for (event, at) in events.by_ref() {
        if matches!(event, Event::Start(Tag::Item)) {
            line += text[counted..at.start].matches('\n').count();
            counted = at.start;
            read.line = line;
        }
        if matches!(
            event,
            Event::Text(_)
                | Event::Code(_)
                | Event::InlineMath(_)
                | Event::DisplayMath(_)
                | Event::InlineHtml(_)
                | Event::TaskListMarker(_)
                | Event::Start(
                    Tag::CodeBlock(_) | Tag::HtmlBlock | Tag::Link { .. } | Tag::Image { .. }
                )
        ) {
            shown.push(at.clone());
        }
        match event {
            Event::Start(tag) => read.start(tag)?,
            Event::End(tag) => {
                match tag {
                    TagEnd::TableCell => cell_end = at.end,
                    // The parser drops the cells after the last column.
                    TagEnd::TableHead | TagEnd::TableRow => {
                        let rest = text.get(cell_end..at.end).unwrap_or("");
                        let rest = rest.trim_matches(|c: char| c == '|' || c.is_whitespace());
                        if !rest.is_empty() {
                            read.odd(&format!(
                                "text after the last column of a table row: {rest}"
                            ));
                        }
                    }
                    _ => {}
                }
                read.end(tag);
            }
            Event::Text(t) => match &mut read.code {
                Some((_, code)) => code.push_str(&t),
                None => read.run(&t, false, None),
            },
            Event::Code(t) => read.run(&t, true, None),
            // The parser takes `$5-$10` as a formula. As in Pandoc, a digit
            // may not follow the closing `$`, and here also no letter or digit
            // may be before the opening one.
            Event::InlineMath(t) => {
                if text[..at.start].ends_with(char::is_alphanumeric)
                    || text[at.end..].starts_with(|c: char| c.is_ascii_digit())
                {
                    read.run(&format!("${t}$"), false, None);
                    // Marks inside it were not read.
                    let kept = format!("Text between dollar signs was kept as text: ${t}$");
                    note(&mut read.out.checks, &kept);
                } else {
                    let after = text[at.end..].starts_with(char::is_alphabetic);
                    if let Some(check) = dollar_check(&t, after) {
                        note(&mut read.out.checks, &check);
                    }
                    read.formula(&t, false);
                }
            }
            Event::DisplayMath(t) => {
                read.formula(&t, true);
                read.display.push(t.trim().to_string());
            }
            Event::SoftBreak | Event::HardBreak => read.run(" ", false, None),
            Event::Html(html) => read.html(&html),
            Event::InlineHtml(tag) => read.inline_html(&tag),
            Event::Rule => {
                read.flush();
                read.odd("a horizontal line");
            }
            Event::TaskListMarker(done) => {
                read.odd("a task list mark is kept as text");
                read.run(if done { "[x] " } else { "[ ] " }, false, None);
            }
            // Footnotes are not turned on.
            Event::FootnoteReference(_) => {}
        }
    }
    read.flush();
    let definitions = events.reference_definitions();
    let used: HashSet<_> = read
        .labels
        .iter()
        .filter_map(|label| definitions.get(label).map(|d| d.span.start))
        .collect();
    let spans = definitions.iter().map(|d| d.1.span.clone()).collect();
    unused_definitions(&mut read, text, spans, &used, shown);
    read.put_title();
    read.lower_chapters();
    read.count_changes();
    Ok(read.out)
}
