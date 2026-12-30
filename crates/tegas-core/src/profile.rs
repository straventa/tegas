//! Profiles (section 14): what a kind of document must have.

use std::collections::{BTreeSet, HashMap, HashSet};

use sha2::{Digest, Sha256};

use crate::ast::Document;
use crate::ast::*;
use crate::check::Facts;
use crate::decimal::Decimal;
use crate::diag::{pos, Pos, Sink};
use crate::front::Front;
use crate::inline::split_type;
use crate::json::{self, Json};
use crate::value::{self, TypeName, Value};

type Type = (String, Option<String>);
type Words = HashMap<String, HashMap<String, HashMap<String, String>>>;

/// Profile names that were first released with engine 0.3.0. A file that an
/// older engine sealed may hold a profile of its own with such a name.
pub const FIRST_IN_0_3_0: &[&str] = &["acceptance-record"];

/// Whether the profile bytes are released ones, with `found` as their hash and
/// `listed` as the hash of the released file of the same name and version.
/// `own_name` lets other bytes be a profile of the file's own. `None` is a
/// changed copy of a released profile.
fn released_state(listed: Option<&str>, found: &str, own_name: bool) -> Option<bool> {
    match listed {
        Some(hash) if hash == found => Some(true),
        Some(_) if !own_name => None,
        _ => Some(false),
    }
}

/// Whether the bytes have a `profile-format` higher than this program knows.
pub fn newer_format(bytes: &[u8]) -> bool {
    let json = std::str::from_utf8(bytes)
        .ok()
        .and_then(|source| json::parse(source, 64).ok());
    matches!(
        json.as_ref().and_then(|j| j.get("profile-format")),
        Some(Json::Number(n))
            if n.bytes().all(|b| b.is_ascii_digit()) && !matches!(n.as_str(), "0" | "1" | "2")
    )
}

/// A label, title or word: one line of text. `plain` also forbids the hidden
/// characters of section 3, which could turn the text around.
fn one_line(text: &str, plain: bool) -> bool {
    !text.trim().is_empty()
        && text.chars().count() <= 80
        && !text
            .chars()
            .any(|c| c.is_control() || (plain && value::is_forbidden(c)))
}

#[derive(Debug)]
pub struct Profile {
    pub name: String,
    pub version: String,
    pub title: String,
    pub untagged_warning: bool,
    pub fields: HashMap<String, Type>,
    pub enums: HashMap<String, Vec<String>>,
    /// Section key, column key, type and `list`.
    pub columns: HashMap<String, HashMap<String, (Type, bool)>>,
    pub rules: Vec<Rule>,
    /// Language tag, front matter key and the label that is shown for it.
    pub labels: HashMap<String, HashMap<String, String>>,
    /// Language tag and the title that is shown in the profile line.
    pub titles: HashMap<String, String>,
    /// Language tag, enum list, value and the word that is shown for it.
    pub words: Words,
    /// True if the program knows these bytes as a released profile.
    pub released: bool,
}

#[derive(Debug)]
pub struct When {
    pub name: String,
    pub values: Vec<String>,
}

#[derive(Debug)]
pub enum Rule {
    RequiredField(String, Option<When>),
    RequiredSection(String),
    RequiredColumn(String, String, Option<When>),
    Unique(String, String),
    MinSection(String, usize),
    MinType(TypeName, usize),
    MinTags(Vec<String>, usize),
    /// A section, and a column that the total row must add up.
    TotalRequired(String, Option<String>),
    Product(String, [String; 2], String),
    TotalEquals(String, String, String),
}

/// The released profiles that this program knows, by file name.
const RELEASED: &str = include_str!("../../../profiles/SHA256SUMS");

fn released_hash(file: &str) -> Option<&'static str> {
    RELEASED.lines().find_map(|line| {
        let (hash, name) = line.split_once("  ")?;
        (name == file).then_some(hash)
    })
}

fn members<'a>(json: &'a Json, needed: &[&str], optional: &[&str]) -> Option<&'a Json> {
    let Json::Object(all) = json else {
        return None;
    };
    let known = all
        .iter()
        .all(|(k, _)| needed.contains(&k.as_str()) || optional.contains(&k.as_str()));
    (known && needed.iter().all(|n| json.get(n).is_some())).then_some(json)
}

fn text(json: &Json, name: &str) -> Option<String> {
    json.get(name)?.as_str().map(String::from)
}

fn integer(json: &Json, name: &str) -> Option<usize> {
    match json.get(name)? {
        Json::Number(n) => n.parse().ok(),
        _ => None,
    }
}

fn texts(json: &Json) -> Option<Vec<String>> {
    match json {
        Json::Array(items) => items.iter().map(|i| i.as_str().map(String::from)).collect(),
        _ => None,
    }
}

fn entries(json: Option<&Json>) -> Option<&[(String, Json)]> {
    match json {
        None => Some(&[]),
        Some(Json::Object(all)) => Some(all),
        Some(_) => None,
    }
}

impl Profile {
    /// Reads the bytes of the profile `name@version`.
    pub fn parse(id: &str, bytes: &[u8]) -> Result<Profile, &'static str> {
        Profile::parse_for(id, bytes, false)
    }

    /// As `parse`, for the profile in a file that an engine before 0.3.0
    /// sealed: a name of `FIRST_IN_0_3_0` with other bytes than the released
    /// ones is then a profile of the file's own (SEAL 12.1).
    pub fn parse_sealed(id: &str, bytes: &[u8]) -> Result<Profile, &'static str> {
        let name = id.split_once('@').map_or(id, |(name, _)| name);
        Profile::parse_for(id, bytes, FIRST_IN_0_3_0.contains(&name))
    }

    fn parse_for(id: &str, bytes: &[u8], own_name: bool) -> Result<Profile, &'static str> {
        let found: String = Sha256::digest(bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let listed = released_hash(&format!("{id}.json"));
        let released = released_state(listed, &found, own_name)
            .ok_or("this is a changed copy of a released profile")?;
        let text = std::str::from_utf8(bytes).map_err(|_| "the file is not UTF-8")?;
        let json = json::parse(text, 32)?;
        let mut profile =
            Profile::from_json(&json).ok_or("a member is wrong, missing or unknown")?;
        profile.released = released;
        if format!("{}@{}", profile.name, profile.version) != id {
            return Err("the name or version is not that of the file");
        }
        Ok(profile)
    }

    fn from_json(json: &Json) -> Option<Profile> {
        let needed = [
            "profile-format",
            "rule-set",
            "name",
            "version",
            "title",
            "untagged-total",
            "rules",
        ];
        let format = integer(json, "profile-format")?;
        let mut optional = vec!["fields", "enums", "columns", "labels"];
        if format == 2 {
            optional.extend(["titles", "words"]);
        }
        members(json, &needed, &optional)?;
        (matches!(format, 1 | 2) && integer(json, "rule-set")? == 1).then_some(())?;
        // Format 1 keeps its looser labels, so that no sealed file is wrong now.
        let plain = format == 2;
        let name = text(json, "name").filter(|n| value::is_slug(n))?;
        let version = text(json, "version").filter(|v| {
            v.split_once('.')
                .is_some_and(|(a, b)| value::is_int(a) && value::is_int(b))
        })?;
        let untagged_warning = match text(json, "untagged-total")?.as_str() {
            "error" => false,
            "warning" => true,
            _ => return None,
        };
        let mut enums = HashMap::new();
        for (list, values) in entries(json.get("enums"))? {
            let values = texts(values)?;
            (value::is_slug(list) && values.iter().all(|v| value::is_enum_value(v)))
                .then_some(())?;
            enums.insert(list.clone(), values);
        }
        let type_of = |text: &str, column: bool| -> Option<(Type, bool)> {
            let (first, list) = match text.strip_suffix(" list") {
                Some(first) if column => (first, true),
                _ => (text, false),
            };
            let (name, argument) = split_type(first, false)?;
            let ty = TypeName::from_name(name)?;
            let allowed = !ty.is_data_only()
                // A formula is only written where the document says so.
                && ty != TypeName::Math
                // A place for a pen is a column, new in format 2.
                && (ty != TypeName::Handwritten || (column && format == 2))
                && (column || !matches!(ty, TypeName::Term | TypeName::Ref | TypeName::Evidence));
            let argument_fits = match argument {
                Some(a) => ty == TypeName::Enum && enums.contains_key(a),
                None => ty != TypeName::Enum,
            };
            // Nobody writes a list with a pen into a box.
            (allowed && argument_fits && !(list && ty == TypeName::Handwritten))
                .then(|| ((name.to_string(), argument.map(String::from)), list))
        };
        let mut fields = HashMap::new();
        for (key, ty) in entries(json.get("fields"))? {
            let core = ["format", "profile", "title", "lang", "theme"];
            (value::is_slug(key) && !core.contains(&key.as_str())).then_some(())?;
            fields.insert(key.clone(), type_of(ty.as_str()?, false)?.0);
        }
        let mut columns = HashMap::new();
        for (section, map) in entries(json.get("columns"))? {
            let mut out = HashMap::new();
            for (column, ty) in entries(Some(map))? {
                out.insert(column.clone(), type_of(ty.as_str()?, true)?);
            }
            columns.insert(section.clone(), out);
        }
        let mut labels = HashMap::new();
        for (tag, map) in entries(json.get("labels"))? {
            value::check(TypeName::Language, tag, None)?;
            let mut out = HashMap::new();
            for (key, label) in entries(Some(map))? {
                // A label is one line of text, for a key that is shown.
                let label = label.as_str().filter(|l| one_line(l, plain))?;
                (key == "profile" || fields.contains_key(key)).then_some(())?;
                out.insert(key.clone(), label.to_string());
            }
            labels.insert(tag.clone(), out);
        }
        let mut titles = HashMap::new();
        for (tag, title) in entries(json.get("titles"))? {
            value::check(TypeName::Language, tag, None)?;
            let title = title.as_str().filter(|t| one_line(t, plain))?;
            titles.insert(tag.clone(), title.to_string());
        }
        let words = words(json.get("words"), &enums)?;
        let title = text(json, "title").filter(|t| !plain || one_line(t, plain))?;
        let Json::Array(rules) = json.get("rules")? else {
            return None;
        };
        let rules = rules.iter().map(rule).collect::<Option<Vec<_>>>()?;
        Some(Profile {
            name,
            version,
            title,
            untagged_warning,
            fields,
            enums,
            columns,
            rules,
            labels,
            titles,
            words,
            released: false,
        })
    }
}

/// The `words` member. A language that gives words for a list gives one for
/// each value, and no word can be read as another value.
fn words(json: Option<&Json>, enums: &HashMap<String, Vec<String>>) -> Option<Words> {
    let mut out = Words::new();
    for (tag, lists) in entries(json)? {
        value::check(TypeName::Language, tag, None)?;
        let mut of_tag = HashMap::new();
        for (list, words) in entries(Some(lists))? {
            let values = enums.get(list)?;
            let mut of_list = HashMap::new();
            let mut seen = HashSet::new();
            for (value, word) in entries(Some(words))? {
                let word = word.as_str().filter(|w| one_line(w, true))?;
                let another = |v: &String| v != value && v.eq_ignore_ascii_case(word);
                (values.contains(value)
                    && seen.insert(word.to_ascii_lowercase())
                    && !values.iter().any(another))
                .then_some(())?;
                of_list.insert(value.clone(), word.to_string());
            }
            values
                .iter()
                .all(|v| of_list.contains_key(v))
                .then_some(())?;
            of_tag.insert(list.clone(), of_list);
        }
        out.insert(tag.clone(), of_tag);
    }
    Some(out)
}

/// The entry for the tag `lang`, else for its language.
fn for_language<'a, T>(lang: &str, find: impl Fn(&str) -> Option<&'a T>) -> Option<&'a T> {
    find(lang).or_else(|| find(lang.split_once('-')?.0))
}

impl Profile {
    /// What is shown for a value of the list `list` of this profile, in the
    /// language `lang`, or `None` to show it as written (SPEC 14.4). A profile
    /// that is not released shows the value beside its word.
    pub fn shown_value(&self, list: &str, value: &str, lang: &str) -> Option<String> {
        let word = for_language(lang, |tag| self.words.get(tag)?.get(list)?.get(value))?;
        Some(if self.released {
            word.clone()
        } else {
            format!("{word} ({value})")
        })
    }

    /// The label and text of the line that says which profile was used, for a
    /// profile with `titles`.
    pub fn line(&self, lang: &str) -> Option<(String, String)> {
        if self.titles.is_empty() {
            return None;
        }
        let title = for_language(lang, |tag| self.titles.get(tag)).unwrap_or(&self.title);
        Some((
            field_label(Some(self), "profile", lang),
            format!("{title} ({}@{})", self.name, self.version),
        ))
    }
}

/// What is shown for a front matter key, in the language `lang`: the label of
/// the profile for that tag or for its language, else the key in plain words
/// (SPEC 14.4).
pub fn field_label(profile: Option<&Profile>, key: &str, lang: &str) -> String {
    let language = lang.split_once('-').map_or(lang, |(first, _)| first);
    let given = profile.and_then(|p| {
        [lang, language]
            .iter()
            .find_map(|tag| p.labels.get(*tag)?.get(key))
    });
    if let Some(label) = given {
        return label.clone();
    }
    let words = key.replace('-', " ");
    let mut chars = words.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

fn when(json: &Json, key: &str) -> Option<When> {
    let when = members(json.get("when")?, &[key, "in"], &[])?;
    Some(When {
        name: text(when, key)?,
        values: texts(when.get("in")?)?,
    })
}

fn rule(json: &Json) -> Option<Rule> {
    let has = |name: &str| json.get(name).is_some();
    let only = |list: &[&str]| members(json, list, &[]);
    let t = |name: &str| text(json, name);
    Some(match text(json, "kind")?.as_str() {
        "required" if has("field") => {
            only(&["kind", "field"])?;
            Rule::RequiredField(t("field")?, None)
        }
        "required" if has("column") => {
            only(&["kind", "section", "column"])?;
            Rule::RequiredColumn(t("section")?, t("column")?, None)
        }
        "required" => {
            only(&["kind", "section"])?;
            Rule::RequiredSection(t("section")?)
        }
        "required-when" if has("field") => {
            only(&["kind", "field", "when"])?;
            Rule::RequiredField(t("field")?, Some(when(json, "field")?))
        }
        "required-when" => {
            only(&["kind", "section", "column", "when"])?;
            Rule::RequiredColumn(t("section")?, t("column")?, Some(when(json, "column")?))
        }
        "unique" => {
            only(&["kind", "section", "column"])?;
            Rule::Unique(t("section")?, t("column")?)
        }
        "min-count" if has("section") => {
            only(&["kind", "section", "min"])?;
            Rule::MinSection(t("section")?, integer(json, "min")?)
        }
        "min-count" if has("type") => {
            only(&["kind", "type", "min"])?;
            // A place for a pen holds no value, so it could never be met.
            let ty = TypeName::from_name(&t("type")?)?;
            (ty != TypeName::Handwritten).then_some(())?;
            Rule::MinType(ty, integer(json, "min")?)
        }
        "min-count" => {
            only(&["kind", "tags", "min"])?;
            Rule::MinTags(texts(json.get("tags")?)?, integer(json, "min")?)
        }
        "total-required" if has("column") => {
            only(&["kind", "section", "column"])?;
            Rule::TotalRequired(t("section")?, Some(t("column")?))
        }
        "total-required" => {
            only(&["kind", "section"])?;
            Rule::TotalRequired(t("section")?, None)
        }
        "product" => {
            only(&["kind", "section", "factors", "result"])?;
            let factors: [String; 2] = texts(json.get("factors")?)?.try_into().ok()?;
            Rule::Product(t("section")?, factors, t("result")?)
        }
        "total-equals" => {
            only(&["kind", "section", "column", "field"])?;
            Rule::TotalEquals(t("section")?, t("column")?, t("field")?)
        }
        _ => return None,
    })
}

/// One section with its key and the ordinary tables in it.
struct Part<'a> {
    at: Pos,
    tables: Vec<(Pos, &'a Table)>,
    /// Something other than headings is under the heading (SPEC 14.3).
    content: bool,
}

/// Whether a block is content, so that a section that holds it is not empty.
fn is_content(block: &BlockKind) -> bool {
    match block {
        BlockKind::Heading(_) => false,
        BlockKind::Code { text, .. } => !text.trim().is_empty(),
        BlockKind::Table(t) => !t.rows.is_empty(),
        _ => true,
    }
}

fn parts(blocks: &[Block]) -> HashMap<&str, Vec<Part<'_>>> {
    let mut out: HashMap<&str, Vec<Part>> = HashMap::new();
    // The open sections: level, key and place in its list.
    let mut open: Vec<(usize, &str, usize)> = Vec::new();
    let mut tagged = false;
    for block in blocks {
        if is_content(&block.kind) {
            for &(_, key, i) in &open {
                if let Some(part) = out.get_mut(key).and_then(|l| l.get_mut(i)) {
                    part.content = true;
                }
            }
        }
        match &block.kind {
            BlockKind::Heading(h) => {
                while open.last().is_some_and(|o| o.0 >= h.level) {
                    open.pop();
                }
                tagged = h.tag.is_some();
                let list = out.entry(h.key.as_str()).or_default();
                list.push(Part {
                    at: block.span.start,
                    tables: Vec::new(),
                    content: false,
                });
                open.push((h.level, h.key.as_str(), list.len() - 1));
            }
            BlockKind::Table(t) if !tagged => {
                // Headings go from level 2 to 6, so this is a few steps.
                for &(_, key, i) in &open {
                    if let Some(part) = out.get_mut(key).and_then(|l| l.get_mut(i)) {
                        part.tables.push((block.span.start, t));
                    }
                }
            }
            _ => {}
        }
    }
    out
}

fn data_rows(table: &Table) -> impl Iterator<Item = &Row> {
    table.rows.iter().filter(|r| r.kind == RowKind::Data)
}

fn number_of(value: &Value) -> Option<(&Decimal, &str, TypeName)> {
    match value {
        Value::Money { currency, amount } => Some((amount, currency, TypeName::Money)),
        Value::Quantity { number, unit } => Some((number, unit, TypeName::Quantity)),
        Value::Number(d) => Some((d, "", TypeName::Number)),
        _ => None,
    }
}

/// Where the two factors and the result of a product are in a table.
fn product_columns(table: &Table, factors: &[String; 2], result: &str) -> Option<[usize; 3]> {
    Some([
        table.column(&factors[0])?,
        table.column(&factors[1])?,
        table.column(result)?,
    ])
}

/// The type of the result, if the types of these columns can be multiplied.
fn product_type(table: &Table, [a, b, r]: [usize; 3]) -> Option<&str> {
    let ty = |i: usize| table.columns[i].ty.as_ref().map_or("", |t| t.name.as_str());
    let other = if ty(a) == "count" { b } else { a };
    let counted = ty(a) == "count" || ty(b) == "count";
    let numeric = matches!(ty(other), "count" | "number" | "money" | "quantity");
    let single = [a, b, r].iter().all(|&i| !table.columns[i].list);
    (counted && numeric && ty(r) == ty(other) && single).then(|| ty(other))
}

/// Whether a column has the type that the profile fixes for it in a section.
fn declared(column: &Column, (name, argument): &Type, list: bool) -> bool {
    let same = |t: &TypeSpec| &t.name == name && &t.argument == argument;
    column.ty.as_ref().is_some_and(same) && column.list == list
}

/// A table that no product rule checks, although it has the column keys and the
/// types that a rule multiplies in its section (T2015). Only the profile
/// decides this: no word of the document is guessed.
fn unchecked_products(
    profile: &Profile,
    blocks: &[Block],
    parts: &HashMap<&str, Vec<Part>>,
    sink: &mut Sink,
) {
    let rules: Vec<_> = profile
        .rules
        .iter()
        .filter_map(|r| match r {
            Rule::Product(section, factors, result) => Some((section, factors, result)),
            _ => None,
        })
        .collect();
    let checked: BTreeSet<Pos> = rules
        .iter()
        .flat_map(|&(section, factors, result)| {
            let tables = parts.get(section.as_str()).into_iter().flatten();
            tables
                .flat_map(|p| &p.tables)
                .filter(move |(_, t)| product_columns(t, factors, result).is_some())
                .map(|&(at, _)| at)
        })
        .collect();
    let mut tagged = false;
    for block in blocks {
        let table = match &block.kind {
            BlockKind::Heading(h) => {
                tagged = h.tag.is_some();
                continue;
            }
            BlockKind::Table(t) if !tagged && !checked.contains(&block.span.start) => t,
            _ => continue,
        };
        let mut ways: Vec<String> = Vec::new();
        for &(section, factors, result) in &rules {
            let Some(found) = product_columns(table, factors, result) else {
                continue;
            };
            let columns = profile.columns.get(section);
            let same = found.iter().all(|&i| {
                let column = &table.columns[i];
                columns
                    .and_then(|c| c.get(&column.key))
                    .is_none_or(|(ty, list)| declared(column, ty, *list))
            });
            // An id can be used once, so a section that is there gets the rows.
            let way = if parts.contains_key(section.as_str()) {
                format!("move the rows into the section `{section}`")
            } else {
                format!("give the section the id `{section}`")
            };
            if same && product_type(table, found).is_some() && !ways.contains(&way) {
                ways.push(way);
            }
        }
        if !ways.is_empty() {
            let detail = format!(
                "The products in this table are not checked. To check them, {}",
                ways.join(", or ")
            );
            sink.warn(2015, block.span.start, detail);
        }
    }
}

fn product(table: &Table, at: Pos, names: (&[String; 2], &str), sink: &mut Sink) {
    let (factors, result) = names;
    let Some(found @ [a, b, r]) = product_columns(table, factors, result) else {
        return;
    };
    let Some(other) = product_type(table, found) else {
        sink.add(2010, at, "These columns cannot be multiplied");
        return;
    };
    let kind = TypeName::from_name(other).unwrap_or(TypeName::Number);
    let counted = table.columns[a]
        .ty
        .as_ref()
        .is_some_and(|t| t.name == "count");
    for row in data_rows(table) {
        let get = |i: usize| row.cells[i].value().and_then(number_of);
        let (Some(x), Some(y), Some(z)) = (get(a), get(b), get(r)) else {
            continue;
        };
        let unit = if counted { y.1 } else { x.1 };
        let wanted = x.0.mul(y.0);
        if &wanted != z.0 || unit != z.1 {
            sink.add(
                2010,
                row.cells[r].span.start,
                format!("The product is {}", value::spell(kind, unit, &wanted)),
            );
        }
    }
}

/// A column that a rule needs added up must have `sum`, and a value in the
/// total row. False if it has no `sum`. A table without the column is fine here.
fn summed(table: &Table, key: &str, code: u16, sink: &mut Sink) -> bool {
    let Some(n) = table.column(key) else {
        return true;
    };
    let column = &table.columns[n];
    if !column.sum {
        let at = column.ty.as_ref().map_or(column.span.start, |t| t.pos);
        let detail = format!("The column `{key}` must be added up. Add `sum` to its header");
        sink.add(code, at, detail);
        return false;
    }
    for row in table.rows.iter().filter(|r| r.kind == RowKind::Total) {
        if row.cells[n].is_blank() {
            let detail = format!("The total of `{key}` is blank");
            sink.add(code, row.cells[n].span.start, detail);
        }
    }
    true
}

/// The deepest heading level of the contents list that a document asks for. A
/// profile that declares the field `contents` takes the key over, and then
/// there is no list (SPEC 4).
pub fn contents_depth(document: &Document, profile: Option<&Profile>) -> Option<usize> {
    if profile.is_some_and(|p| p.fields.contains_key("contents")) {
        return None;
    }
    document.front_value("contents")?.parse().ok()
}

/// Whether a document asks for a page code on its pages. A profile that
/// declares the field `page-code` takes the key over (SPEC 4).
pub fn wants_page_code(document: &Document, profile: Option<&Profile>) -> bool {
    !profile.is_some_and(|p| p.fields.contains_key("page-code"))
        && document.front_value("page-code") == Some("yes")
}

/// The title of the contents list, which only the language sets.
pub fn contents_title(lang: &str) -> &'static str {
    if lang.split('-').next() == Some("id") {
        "Daftar isi"
    } else {
        "Contents"
    }
}

/// The front matter and section rules of a profile (T20xx).
pub(crate) fn check(
    profile: &Profile,
    front: &Front,
    blocks: &[Block],
    facts: &Facts,
    sink: &mut Sink,
) {
    let name_at = front.field("profile").map_or(pos(1, 1), |f| {
        pos(f.span.start.line, f.span.end.column - f.raw.chars().count())
    });
    let close = pos(front.close, 1);
    // A declared `contents` or `page-code` is found in `fields` and is then an
    // ordinary key.
    let core = [
        "format",
        "profile",
        "title",
        "lang",
        "theme",
        "contents",
        "page-code",
    ];
    for field in &front.fields {
        if !core.contains(&field.key.as_str()) && !profile.fields.contains_key(&field.key) {
            sink.add(
                2012,
                field.span.start,
                format!("`{}` is not known", field.key),
            );
        }
    }
    let parts = parts(blocks);
    let empty = Vec::new();
    let part = |key: &str| parts.get(key).unwrap_or(&empty);

    for (section, columns) in &profile.columns {
        for p in part(section) {
            for (_, table) in &p.tables {
                for c in &table.columns {
                    let Some((ty, list)) = columns.get(&c.key) else {
                        continue;
                    };
                    if !declared(c, ty, *list) {
                        let at = c.ty.as_ref().map_or(c.span.start, |t| t.pos);
                        let detail = format!("The column `{}` must be {}", c.key, ty.0);
                        sink.add(2011, at, detail);
                    }
                }
            }
        }
    }

    unchecked_products(profile, blocks, &parts, sink);

    for rule in &profile.rules {
        match rule {
            Rule::RequiredField(field, condition) => {
                let holds = condition.as_ref().is_none_or(|w| {
                    front
                        .field(&w.name)
                        .is_some_and(|f| w.values.contains(&f.raw))
                });
                if holds && front.field(field).is_none() {
                    sink.add(2003, close, format!("`{field}` is needed"));
                }
            }
            Rule::RequiredSection(section) => {
                if part(section).is_empty() {
                    sink.add(2004, name_at, format!("The section `{section}` is needed"));
                }
                for p in part(section).iter().filter(|p| !p.content) {
                    let detail = format!(
                        "The section `{section}` is needed and has nothing under its heading. Write its content there"
                    );
                    sink.add(2014, p.at, detail);
                }
            }
            Rule::RequiredColumn(section, column, condition) => {
                for p in part(section) {
                    if p.tables.is_empty() && condition.is_none() {
                        let detail =
                            format!("`{section}` needs a table with the column `{column}`");
                        sink.add(2005, p.at, detail);
                    }
                    for (at, table) in &p.tables {
                        required_column(*at, table, column, condition.as_ref(), sink);
                    }
                }
            }
            Rule::Unique(section, column) => {
                for p in part(section) {
                    let mut seen = HashSet::new();
                    for (_, table) in &p.tables {
                        let Some(n) = table.column(column) else {
                            continue;
                        };
                        for row in data_rows(table) {
                            let cell = &row.cells[n];
                            if !cell.is_blank() && !seen.insert(cell.plain_text()) {
                                sink.add(2007, cell.span.start, "This value is there twice");
                            }
                        }
                    }
                }
            }
            Rule::MinSection(section, min) => {
                for p in part(section) {
                    let rows: usize = p.tables.iter().map(|t| data_rows(t.1).count()).sum();
                    if rows < *min {
                        let rows = if *min == 1 { "row" } else { "rows" };
                        sink.add(2008, p.at, format!("`{section}` needs {min} {rows}"));
                    }
                }
            }
            Rule::MinType(ty, min) => {
                if facts.values.get(ty).copied().unwrap_or(0) < *min {
                    let (values, are) = if *min == 1 {
                        ("value", "is")
                    } else {
                        ("values", "are")
                    };
                    let detail = format!("{min} {values} of type {} {are} needed", ty.name());
                    sink.add(2008, name_at, detail);
                }
            }
            Rule::MinTags(tags, min) => {
                let found = blocks
                    .iter()
                    .filter(|b| match &b.kind {
                        BlockKind::Heading(h) => h.tag.as_ref().is_some_and(|t| tags.contains(t)),
                        _ => false,
                    })
                    .count();
                if found < *min {
                    let tags = tags.join(" or ");
                    let detail = if *min == 1 {
                        format!("1 heading tagged {tags} is needed")
                    } else {
                        format!("{min} headings tagged {tags} are needed")
                    };
                    sink.add(2008, name_at, detail);
                }
            }
            Rule::TotalRequired(section, column) => {
                // The results of a product in this section are what to add up.
                let results = profile.rules.iter().filter_map(|r| match r {
                    Rule::Product(s, _, result) if s == section => Some(result),
                    _ => None,
                });
                for p in part(section) {
                    for (at, table) in &p.tables {
                        if !table.rows.iter().any(|r| r.kind == RowKind::Total) {
                            sink.add(2009, *at, "This table needs a total row");
                            continue;
                        }
                        for key in column.iter().chain(results.clone()) {
                            summed(table, key, 2009, sink);
                        }
                    }
                }
            }
            Rule::Product(section, factors, result) => {
                for p in part(section) {
                    for (at, table) in &p.tables {
                        product(table, *at, (factors, result), sink);
                    }
                }
            }
            Rule::TotalEquals(section, column, field) => {
                let Some(wanted) = front.field(field).and_then(|f| f.value.as_ref()) else {
                    continue;
                };
                for p in part(section) {
                    for (_, table) in &p.tables {
                        let Some(n) = table.column(column) else {
                            continue;
                        };
                        if !summed(table, column, 2013, sink) {
                            continue;
                        }
                        for row in table.rows.iter().filter(|r| r.kind == RowKind::Total) {
                            let cell = &row.cells[n];
                            if cell.value().is_some_and(|v| v != wanted) {
                                sink.add(
                                    2013,
                                    cell.span.start,
                                    format!("The total is not the same as `{field}`"),
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}

fn required_column(at: Pos, table: &Table, column: &str, when: Option<&When>, sink: &mut Sink) {
    let found = table.column(column);
    let other = when.and_then(|w| table.column(&w.name));
    let mut missing = false;
    for row in data_rows(table) {
        let holds = match when {
            None => true,
            Some(w) => other.is_some_and(|o| w.values.contains(&row.cells[o].plain_text())),
        };
        if !holds {
            continue;
        }
        match found {
            Some(n) => {
                if row.cells[n].is_blank() && !table.columns[n].is_handwritten() {
                    sink.add(
                        2006,
                        row.cells[n].span.start,
                        format!("`{column}` is needed"),
                    );
                }
            }
            None => missing = true,
        }
    }
    if found.is_none() && (when.is_none() || missing) {
        sink.add(2005, at, format!("The column `{column}` is needed"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_for_a_pen_cannot_be_a_list() {
        let made = |ty: &str| {
            let text = format!(
                "{{\"profile-format\":2,\"rule-set\":1,\"name\":\"own\",\"version\":\"1.0\",\
                 \"title\":\"Own\",\"untagged-total\":\"error\",\
                 \"columns\":{{\"signers\":{{\"signature\":\"{ty}\"}}}},\"rules\":[]}}"
            );
            Profile::parse("own@1.0", text.as_bytes()).map(drop)
        };
        assert!(made("handwritten").is_ok());
        assert!(made("handwritten list").is_err());
    }

    #[test]
    fn a_name_that_is_new_may_have_other_bytes_in_an_older_file() {
        assert_eq!(released_state(None, "a", false), Some(false));
        assert_eq!(released_state(Some("a"), "a", false), Some(true));
        assert_eq!(released_state(Some("a"), "b", false), None);
        assert_eq!(released_state(Some("a"), "b", true), Some(false));
        assert_eq!(released_state(Some("a"), "a", true), Some(true));
    }

    fn parsed(members: &str) -> Result<Profile, &'static str> {
        let text = format!(
            r#"{{"rule-set": 1, "name": "note", "version": "1.0", "title": "Note", "untagged-total": "error", "rules": [], "enums": {{"state": ["pass", "fail"]}}, {members}}}"#
        );
        Profile::parse("note@1.0", text.as_bytes())
    }

    #[test]
    fn released_format_2_profiles_have_english_and_indonesian_words() {
        for (id, bytes) in crate::BUILTIN_PROFILES {
            let profile = Profile::parse(id, bytes).unwrap();
            if profile.titles.is_empty() {
                continue;
            }
            for tag in ["en", "id"] {
                assert!(profile.titles.contains_key(tag), "{id} {tag}");
                for list in profile.enums.keys() {
                    let words = profile.words.get(tag).and_then(|w| w.get(list));
                    assert!(words.is_some(), "{id} {tag} {list}");
                }
            }
        }
    }

    #[test]
    fn words_and_titles() {
        let two = |words: &str| {
            parsed(&format!(
                r#""profile-format": 2, "words": {{"id": {{"state": {words}}}}}"#
            ))
        };
        let profile = two(r#"{"pass": "Lulus", "fail": "Gagal"}"#).unwrap();
        for lang in ["id", "id-ID"] {
            assert_eq!(
                profile.shown_value("state", "pass", lang).as_deref(),
                Some("Lulus (pass)")
            );
        }
        assert_eq!(profile.shown_value("state", "pass", "en"), None);
        assert_eq!(profile.line("id"), None);
        // A word may be its own value.
        assert!(two(r#"{"pass": "Pass", "fail": "Gagal"}"#).is_ok());
        for wrong in [
            r#"{"pass": "Lulus"}"#,
            r#"{"pass": "Lulus", "fail": "Gagal", "other": "X"}"#,
            r#"{"pass": "Lulus", "fail": "lulus"}"#,
            r#"{"pass": "Fail", "fail": "Gagal"}"#,
            r#"{"pass": " ", "fail": "Gagal"}"#,
            r#"{"pass": "Lu\u202elus", "fail": "Gagal"}"#,
        ] {
            assert!(two(wrong).is_err(), "{wrong}");
        }
        for wrong in [
            r#""profile-format": 1, "words": {}"#,
            r#""profile-format": 1, "titles": {}"#,
            r#""profile-format": 3"#,
            r#""profile-format": 2, "words": {"id": {"other": {}}}"#,
            r#""profile-format": 2, "words": {"zz-zz-zz": {}}"#,
            r#""profile-format": 2, "titles": {"en": "No\u202ete"}"#,
            r#""profile-format": 2, "labels": {"en": {"profile": "Ty\u202epe"}}"#,
        ] {
            assert!(parsed(wrong).is_err(), "{wrong}");
        }
        // A file of format 1 keeps the labels that it could always have.
        assert!(
            parsed(r#""profile-format": 1, "labels": {"en": {"profile": "Ty\u202epe"}}"#).is_ok()
        );
        let titled = parsed(
            r#""profile-format": 2, "titles": {"id": "Catatan"}, "labels": {"id": {"profile": "Jenis dokumen"}}"#,
        )
        .unwrap();
        assert_eq!(
            titled.line("id-ID"),
            Some(("Jenis dokumen".into(), "Catatan (note@1.0)".into()))
        );
        assert_eq!(
            titled.line("en"),
            Some(("Profile".into(), "Note (note@1.0)".into()))
        );
    }

    #[test]
    fn a_higher_profile_format_is_newer() {
        assert!(newer_format(br#"{"profile-format": 3}"#));
        for not in [
            r#"{"profile-format": 2}"#,
            r#"{"profile-format": "3"}"#,
            "3",
        ] {
            assert!(!newer_format(not.as_bytes()), "{not}");
        }
    }
}
