use std::collections::BTreeSet;
use std::path::Path;

use tegas_core::json::{self, Json};
use tegas_core::profile::{Profile, Rule, When};

use crate::context::{self, Format, Global, Outcome};

#[derive(clap::Args)]
pub struct Args {
    /// Show what one profile needs: `invoice`, or `invoice@1.0`
    name: Option<String>,
}

pub fn run(args: &Args, global: &Global) -> Result<Outcome, String> {
    if let Some(name) = &args.name {
        return show(global, name);
    }
    let outcome = list(
        global,
        tegas_core::BUILTIN_PROFILES,
        global.profile_dir.as_deref(),
        None,
        |id| {
            let bytes = global.profile(id)?;
            Some(match Profile::parse(id, &bytes) {
                Ok(p) => Ok((p.title, p.released)),
                Err(why) => Err(why.to_string()),
            })
        },
    )?;
    if global.format == Format::Text {
        eprintln!("`tegas profiles NAME` shows what one type needs.");
    }
    Ok(outcome)
}

/// The names `name@version` of the built-in files and of those of your folder.
fn ids(builtin: &[(&str, &[u8])], dir: Option<&Path>) -> Result<BTreeSet<String>, String> {
    let mut ids: BTreeSet<String> = builtin.iter().map(|p| p.0.to_string()).collect();
    if let Some(dir) = dir {
        let fail = |e: std::io::Error| format!("cannot read {}: {e}", dir.display());
        for entry in std::fs::read_dir(dir).map_err(fail)? {
            let name = entry.map_err(fail)?.file_name();
            let id = name.to_str().and_then(|n| n.strip_suffix(".json"));
            if let Some(id) = id.filter(|id| id.contains('@')) {
                ids.insert(id.to_string());
            }
        }
    }
    Ok(ids)
}

/// The profile that `name` means: `name@version` itself, or the newest version
/// of `name`. An unknown one is an error that names all the types.
pub fn find(name: &str, dir: Option<&Path>) -> Result<String, String> {
    let ids = ids(tegas_core::BUILTIN_PROFILES, dir)?;
    if ids.contains(name) {
        return Ok(name.to_string());
    }
    let number = |id: &&String| {
        let version = id.split_once('@').map_or("", |v| v.1);
        let (major, minor) = version.split_once('.').unwrap_or((version, ""));
        let read = |n: &str| n.parse::<u64>().unwrap_or(0);
        (read(major), read(minor))
    };
    let kind = |id: &str| id.split_once('@').map_or("", |v| v.0).to_string();
    if let Some(id) = ids.iter().filter(|id| kind(id) == name).max_by_key(number) {
        return Ok(id.clone());
    }
    let types: BTreeSet<String> = ids.iter().map(|id| kind(id)).collect();
    let types: Vec<String> = types.into_iter().collect();
    Err(format!(
        "`{name}` is not a known document type or version. The types are: {}",
        types.join(", ")
    ))
}

/// Lists the built-in files and those of your folder, by `name@version`.
/// `read` gives the title and whether the file is a released one, or why it is
/// wrong. With `default`, the list says which one that is.
pub fn list(
    global: &Global,
    builtin: &[(&str, &[u8])],
    dir: Option<&Path>,
    default: Option<&str>,
    read: impl Fn(&str) -> Option<Result<(String, bool), String>>,
) -> Result<Outcome, String> {
    let ids = ids(builtin, dir)?;
    let mut wrong = false;
    let mut out = String::new();
    let mut list = Vec::new();
    for id in ids {
        let Some(found) = read(&id) else {
            continue;
        };
        let (title, released, error) = match found {
            Ok((title, released)) => (title, released, None),
            Err(why) => (String::new(), false, Some(why)),
        };
        wrong |= error.is_some();
        let is_default = default == Some(id.as_str());
        match &error {
            Some(why) => out.push_str(&format!("{id:<20} wrong: {why}\n")),
            None => {
                let kind = if released { "released" } else { "custom" };
                let mark = if is_default { " (default)" } else { "" };
                out.push_str(&format!("{id:<20} {kind:<9} {title}{mark}\n"));
            }
        }
        let mut members = vec![
            ("name".into(), Json::str(id)),
            ("title".into(), Json::str(title)),
            ("released".into(), Json::Bool(released)),
        ];
        if default.is_some() {
            members.push(("default".into(), Json::Bool(is_default)));
        }
        members.push(("error".into(), error.map_or(Json::Null, Json::str)));
        list.push(Json::Object(members));
    }
    if global.format == Format::Json {
        out = format!("{}\n", Json::Array(list).to_pretty());
    }
    context::print(&out)?;
    Ok(if wrong {
        Outcome::Wrong
    } else {
        Outcome::Right
    })
}

/// A front matter key or a table column, and what a profile asks of it.
#[derive(Default)]
struct Item<'a> {
    key: String,
    /// The type name, the shape of `format`, `profile` and `theme` (SPEC 4), or
    /// `None` if any type will do.
    ty: Option<&'a str>,
    values: Option<&'a [String]>,
    list: bool,
    required: bool,
    when: Option<&'a When>,
    unique: bool,
}

struct Section<'a> {
    key: String,
    required: bool,
    min_rows: usize,
    columns: Vec<Item<'a>>,
}

/// The entry with this key, added at the end if it is not there.
fn entry<'s, 'a>(items: &'s mut Vec<Item<'a>>, key: &str) -> &'s mut Item<'a> {
    let at = items.iter().position(|i| i.key == key).unwrap_or_else(|| {
        items.push(Item {
            key: key.to_string(),
            ..Item::default()
        });
        items.len() - 1
    });
    &mut items[at]
}

fn section<'s, 'a>(all: &'s mut Vec<Section<'a>>, key: &str) -> &'s mut Section<'a> {
    let at = all.iter().position(|s| s.key == key).unwrap_or_else(|| {
        all.push(Section {
            key: key.to_string(),
            required: false,
            min_rows: 0,
            columns: Vec::new(),
        });
        all.len() - 1
    });
    &mut all[at]
}

/// The keys of an object, in the order of the file.
fn keys(json: Option<&Json>) -> impl Iterator<Item = &String> {
    let all = match json {
        Some(Json::Object(all)) => all.as_slice(),
        _ => &[],
    };
    all.iter().map(|m| &m.0)
}

fn condition(when: &When) -> String {
    format!("when {} is {}", when.name, when.values.join(" or "))
}

fn need(item: &Item) -> String {
    let mut text = match item.when {
        _ if item.required => "required".to_string(),
        Some(when) => format!("required {}", condition(when)),
        None => "optional".to_string(),
    };
    if item.unique {
        text.push_str(", no value twice");
    }
    text
}

fn type_text(item: &Item) -> String {
    let mut text = match (item.values, item.ty) {
        (Some(values), _) => format!("one of: {}", values.join(", ")),
        (None, ty) => ty.unwrap_or("any type").to_string(),
    };
    if item.list {
        text.push_str(" (list)");
    }
    text
}

fn members(item: &Item, name: &str) -> Vec<(String, Json)> {
    let strings = |all: &[String]| Json::Array(all.iter().map(Json::str).collect());
    vec![
        (name.into(), Json::str(item.key.as_str())),
        ("type".into(), item.ty.map_or(Json::Null, Json::str)),
        ("values".into(), item.values.map_or(Json::Null, strings)),
        ("required".into(), Json::Bool(item.required)),
        (
            "required-when".into(),
            item.when.map_or(Json::Null, |w| {
                Json::Object(vec![
                    ("key".into(), Json::str(w.name.as_str())),
                    ("in".into(), strings(&w.values)),
                ])
            }),
        ),
    ]
}

/// The rules that are not about one key or column alone, as sentences.
fn sentences(profile: &Profile) -> Vec<String> {
    let mut out = Vec::new();
    for rule in &profile.rules {
        out.push(match rule {
            Rule::Product(s, [a, b], result) => {
                format!("In `{s}`, `{result}` is `{a}` times `{b}` in each row.")
            }
            Rule::TotalRequired(s, column) => {
                let results = profile.rules.iter().filter_map(|r| match r {
                    Rule::Product(at, _, result) if at == s => Some(result),
                    _ => None,
                });
                let mut added: Vec<&String> = column.iter().chain(results).collect();
                added.dedup();
                let added: String = added
                    .iter()
                    .map(|c| format!(" and adds up `{c}`"))
                    .collect();
                format!("Each table in `{s}` has a {{total}} row{added}.")
            }
            Rule::TotalEquals(s, column, field) => {
                format!("The total of `{column}` in `{s}` is the same as `{field}`.")
            }
            Rule::MinType(ty, min) => {
                format!("Values of type {} needed: at least {min}.", ty.name())
            }
            Rule::MinTags(tags, min) => {
                let tags: Vec<String> = tags.iter().map(|t| format!("{{{t}}}")).collect();
                format!(
                    "Headings tagged {} needed: at least {min}.",
                    tags.join(" or ")
                )
            }
            _ => continue,
        });
    }
    let level = if profile.untagged_warning {
        "a warning"
    } else {
        "an error"
    };
    out.push(format!(
        "A row that looks like a total but is not tagged as one is {level}."
    ));
    out
}

/// `profiles NAME`: what a document of this type needs.
fn show(global: &Global, name: &str) -> Result<Outcome, String> {
    let id = find(name, global.profile_dir.as_deref())?;
    let bytes = global
        .profile(&id)
        .ok_or_else(|| format!("cannot read the profile {id}"))?;
    let fail = |why: &str| format!("the profile {id} is wrong: {why}");
    let profile = Profile::parse(&id, &bytes).map_err(fail)?;
    // The profile has no order of its keys, so that of the file is used.
    let json = json::parse(&String::from_utf8_lossy(&bytes), 32).map_err(fail)?;

    let mut fields: Vec<Item> = Vec::new();
    for (key, ty) in [
        ("format", "1"),
        ("profile", "name@version"),
        ("title", "text"),
    ] {
        let item = entry(&mut fields, key);
        (item.ty, item.required) = (Some(ty), true);
    }
    entry(&mut fields, "lang").ty = Some("language");
    entry(&mut fields, "theme").ty = Some("name@version");
    for key in keys(json.get("fields")) {
        if let Some((ty, argument)) = profile.fields.get(key) {
            let item = entry(&mut fields, key);
            item.ty = Some(ty);
            item.values = argument
                .as_ref()
                .and_then(|a| profile.enums.get(a))
                .map(Vec::as_slice);
        }
    }

    // Sections and columns in the order of the rules, then of the file.
    let mut sections: Vec<Section> = Vec::new();
    for rule in &profile.rules {
        match rule {
            Rule::RequiredField(field, when) => {
                let item = entry(&mut fields, field);
                item.required |= when.is_none();
                item.when = when.as_ref();
            }
            Rule::RequiredSection(s) => section(&mut sections, s).required = true,
            Rule::RequiredColumn(s, column, when) => {
                let item = entry(&mut section(&mut sections, s).columns, column);
                item.required |= when.is_none();
                item.when = when.as_ref();
            }
            Rule::Unique(s, column) => {
                entry(&mut section(&mut sections, s).columns, column).unique = true;
            }
            Rule::MinSection(s, min) => section(&mut sections, s).min_rows = *min,
            _ => {}
        }
    }
    for key in keys(json.get("columns")) {
        let columns = &mut section(&mut sections, key).columns;
        for column in keys(json.get("columns").and_then(|c| c.get(key))) {
            let found = profile.columns.get(key).and_then(|c| c.get(column));
            if let Some(((ty, argument), list)) = found {
                let item = entry(columns, column);
                (item.ty, item.list) = (Some(ty.as_str()), *list);
                item.values = argument
                    .as_ref()
                    .and_then(|a| profile.enums.get(a))
                    .map(Vec::as_slice);
            }
        }
    }
    let roles = profile.enums.get("signer-role");
    let rules = sentences(&profile);
    // Language tag, list and the word for each value, in the order of the file.
    let words = json.get("words").filter(|_| !profile.words.is_empty());

    if global.format == Format::Json {
        let list = |all: &[Item], name: &str| {
            Json::Array(all.iter().map(|i| Json::Object(members(i, name))).collect())
        };
        let sections = sections.iter().map(|s| {
            let columns = s.columns.iter().map(|c| {
                let mut all = members(c, "key");
                all.push(("list".into(), Json::Bool(c.list)));
                all.push(("unique".into(), Json::Bool(c.unique)));
                Json::Object(all)
            });
            Json::Object(vec![
                ("key".into(), Json::str(s.key.as_str())),
                ("required".into(), Json::Bool(s.required)),
                ("min-rows".into(), Json::num(s.min_rows)),
                ("columns".into(), Json::Array(columns.collect())),
            ])
        });
        let strings = |all: &[String]| Json::Array(all.iter().map(Json::str).collect());
        let mut out = vec![
            ("name".into(), Json::str(id.as_str())),
            ("title".into(), Json::str(profile.title.as_str())),
            ("released".into(), Json::Bool(profile.released)),
            ("fields".into(), list(&fields, "name")),
            ("sections".into(), Json::Array(sections.collect())),
            (
                "signer-roles".into(),
                strings(roles.map_or(&[], Vec::as_slice)),
            ),
            ("rules".into(), strings(&rules)),
        ];
        out.extend(words.map(|w| ("words".into(), w.clone())));
        context::print(&format!("{}\n", Json::Object(out).to_pretty()))?;
        return Ok(Outcome::Right);
    }

    let kind = if profile.released {
        "released"
    } else {
        "custom"
    };
    let mut lines = vec![
        format!("{id}: {} ({kind})", profile.title),
        String::new(),
        "Front matter keys".into(),
    ];
    let row =
        |indent: &str, i: &Item| format!("{indent}{:<18} {}; {}", i.key, need(i), type_text(i));
    lines.extend(fields.iter().map(|f| row("  ", f)));
    if !sections.is_empty() {
        lines.push(String::new());
        lines.push("Sections and table columns".into());
    }
    for s in &sections {
        let mut head = format!(
            "  {} ({}",
            s.key,
            if s.required { "required" } else { "optional" }
        );
        if s.min_rows > 0 {
            head.push_str(&format!(", table rows: at least {}", s.min_rows));
        }
        head.push(')');
        lines.push(head);
        lines.extend(s.columns.iter().map(|c| row("    ", c)));
    }
    if let Some(roles) = roles {
        lines.push(String::new());
        lines.push(format!("Signer roles: {}", roles.join(", ")));
    }
    if let Some(Json::Object(tags)) = words {
        lines.push(String::new());
        lines.push("Words shown for values".into());
        for (tag, lists) in tags {
            let Json::Object(lists) = lists else {
                continue;
            };
            for (list, words) in lists {
                let Json::Object(words) = words else {
                    continue;
                };
                let words: Vec<String> = words
                    .iter()
                    .filter_map(|(value, word)| Some(format!("{value} = {}", word.as_str()?)))
                    .collect();
                lines.push(format!("  {list} ({tag}): {}", words.join(", ")));
            }
        }
    }
    lines.push(String::new());
    lines.push("Rules".into());
    lines.extend(rules.iter().map(|r| format!("  {r}")));
    lines.push(String::new());
    lines.push("A section key is written after its heading, as {#key}.".into());
    lines.push("A column key is written in its header cell, as {type #key}.".into());
    let out: String = lines
        .iter()
        .map(|l| format!("{}\n", context::safe(l)))
        .collect();
    context::print(&out)?;
    Ok(Outcome::Right)
}
