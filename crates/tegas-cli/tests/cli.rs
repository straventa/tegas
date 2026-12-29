//! The command line: exit codes, output formats and what is written to disk.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use tegas_core::json::{self, Json};

const GOOD: &str = "---\nformat: 1\nprofile: record@1.0\ntitle: T\ndate: 2026-12-24\nowner: A\nstatus: proposed\n---\n\n## Context\n\nWhy.\n\n## Decision\n\nWhat.\n\n## Consequences\n\nSo.\n";

/// A folder of its own for one test.
fn folder(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("folder");
    dir
}

fn tegas(args: &[&str], dir: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_tegas"))
        .args(args)
        .current_dir(dir)
        .output()
        .expect("run")
}

fn out(o: &Output) -> String {
    String::from_utf8(o.stdout.clone()).expect("UTF-8")
}

fn status(o: &Output) -> i32 {
    o.status.code().expect("exit code")
}

#[test]
fn check_and_exit_codes() {
    let dir = folder("check");
    fs::write(dir.join("good.tegas"), GOOD).unwrap();
    fs::write(
        dir.join("bad.tegas"),
        GOOD.replace("2026-12-24", "24/12/2026"),
    )
    .unwrap();

    let good = tegas(&["check", "good.tegas"], &dir);
    assert_eq!(status(&good), 0, "{}", out(&good));
    assert!(out(&good).contains("Facts, names and legal terms were not checked."));

    let bad = tegas(&["check", "good.tegas", "bad.tegas"], &dir);
    assert_eq!(status(&bad), 1);
    assert!(
        out(&bad).contains("bad.tegas:5:7: error T1502"),
        "{}",
        out(&bad)
    );

    assert_eq!(status(&tegas(&["check", "none.tegas"], &dir)), 2);
    assert_eq!(status(&tegas(&["check"], &dir)), 2);
    assert_eq!(status(&tegas(&["nothing"], &dir)), 2);
}

#[test]
fn json_output() {
    let dir = folder("json");
    fs::write(dir.join("bad.tegas"), GOOD.replace("2026-12-24", "x")).unwrap();
    let o = tegas(&["--format", "json", "check", "bad.tegas"], &dir);
    assert_eq!(status(&o), 1);
    let value = json::parse(&out(&o), 16).expect("JSON");
    let Some(Json::Array(files)) = value.get("files") else {
        panic!("no files");
    };
    let Some(Json::Array(list)) = files[0].get("diagnostics") else {
        panic!("no diagnostics");
    };
    assert_eq!(list[0].get("code"), Some(&Json::str("T1502")));
    assert_eq!(value.get("note"), None);
}

#[test]
fn attached_files_need_the_same_case() {
    let dir = folder("files");
    let text = format!("{GOOD}\n![A page](shots/Login.png)\n");
    fs::write(dir.join("a.tegas"), text).unwrap();
    fs::create_dir(dir.join("shots")).unwrap();
    fs::write(dir.join("shots/login.png"), b"x").unwrap();
    let o = tegas(&["check", "a.tegas"], &dir);
    assert!(out(&o).contains("T1704"), "{}", out(&o));
    fs::rename(dir.join("shots/login.png"), dir.join("shots/Login.png")).unwrap();
    assert_eq!(status(&tegas(&["check", "a.tegas"], &dir)), 0);
}

#[test]
fn fmt_changes_the_file_and_check_does_not() {
    let dir = folder("fmt");
    let messy = GOOD.replace("## Context\n", "##  Context\n");
    fs::write(dir.join("a.tegas"), &messy).unwrap();
    assert_eq!(status(&tegas(&["fmt", "--check", "a.tegas"], &dir)), 1);
    assert_eq!(fs::read_to_string(dir.join("a.tegas")).unwrap(), messy);
    assert_eq!(status(&tegas(&["fmt", "a.tegas"], &dir)), 0);
    assert_eq!(fs::read_to_string(dir.join("a.tegas")).unwrap(), GOOD);
    assert_eq!(status(&tegas(&["fmt", "--check", "a.tegas"], &dir)), 0);
    assert_eq!(
        fs::read_dir(&dir).unwrap().count(),
        1,
        "a temporary file stays"
    );

    let broken = format!("{GOOD}\n***\n");
    fs::write(dir.join("b.tegas"), &broken).unwrap();
    assert_eq!(status(&tegas(&["fmt", "b.tegas"], &dir)), 1);
    assert_eq!(fs::read_to_string(dir.join("b.tegas")).unwrap(), broken);
}

#[test]
fn standard_input() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_tegas"))
        .args(["fmt", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("run");
    let input = GOOD.replace("## Context\n", "##  Context\n");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let o = child.wait_with_output().unwrap();
    assert_eq!(out(&o), GOOD);
}

#[test]
fn tree_rules_and_profiles() {
    let dir = folder("lists");
    fs::write(dir.join("a.tegas"), GOOD).unwrap();
    let tree = tegas(&["tree", "a.tegas"], &dir);
    assert_eq!(status(&tree), 0);
    assert!(json::parse(&out(&tree), 16)
        .expect("JSON")
        .get("blocks")
        .is_some());

    let rules = tegas(&["rules"], &dir);
    assert!(out(&rules).contains("T1602  total-mismatch"));

    fs::create_dir(dir.join("mine")).unwrap();
    let own = r#"{"profile-format":1,"rule-set":1,"name":"note","version":"1.0",
        "title":"Note","untagged-total":"error","rules":[]}"#;
    fs::write(dir.join("mine/note@1.0.json"), own).unwrap();
    let profiles = out(&tegas(&["--profile-dir", "mine", "profiles"], &dir));
    assert!(profiles.contains("note@1.0") && profiles.contains("custom"));
    assert!(profiles.contains("uat@1.0") && profiles.contains("released"));

    let note = "---\nformat: 1\nprofile: note@1.0\ntitle: T\n---\n";
    fs::write(dir.join("n.tegas"), note).unwrap();
    assert_eq!(status(&tegas(&["check", "n.tegas"], &dir)), 1);
    let found = tegas(&["check", "n.tegas", "--profile-dir", "mine"], &dir);
    assert_eq!(status(&found), 0, "{}", out(&found));
    assert!(out(&found).contains("custom profile"));
}

#[test]
fn text_output_has_no_control_characters() {
    let dir = folder("control");
    let long = "x".repeat(5000);
    let text = GOOD.replace("2026-12-24", &format!("\u{1b}]0;hi\u{7}\u{9b}{long}"));
    fs::write(dir.join("a.tegas"), text).unwrap();
    let o = tegas(&["check", "a.tegas"], &dir);
    assert_eq!(status(&o), 1);
    let text = out(&o);
    assert!(
        !text.chars().any(|c| c != '\n' && c.is_control()),
        "{text:?}"
    );
    assert!(text.contains("\\u{1b}]0;hi\\u{7}\\u{9b}"), "{text}");
    assert!(text.lines().all(|l| l.chars().count() < 600), "{text}");
}

#[test]
fn baseline_may_name_files_that_are_gone() {
    let dir = folder("baseline");
    let with = |image: &str| format!("{GOOD}\n![A page]({image})\n");
    fs::write(dir.join("old.tegas"), with("old.png")).unwrap();
    fs::write(dir.join("new.tegas"), with("new.png")).unwrap();
    fs::write(dir.join("old.png"), b"x").unwrap();
    fs::write(dir.join("new.png"), b"x").unwrap();
    let o = tegas(&["check", "--baseline", "old.tegas", "new.tegas"], &dir);
    assert_eq!(status(&o), 0, "{}", out(&o));

    let broken = with("old.png").replace("2026-12-24", "x");
    fs::write(dir.join("old.tegas"), broken).unwrap();
    let o = tegas(&["check", "--baseline", "old.tegas", "new.tegas"], &dir);
    assert_eq!(status(&o), 1);
    assert!(
        out(&o).contains("The older version has errors. First, line 5: T1502"),
        "{}",
        out(&o)
    );
}

#[test]
fn a_second_latex_export_keeps_the_same_picture() {
    let dir = folder("latex-twice");
    let png = include_bytes!("../../tegas-render/tests/latex/pic.png");
    std::fs::write(dir.join("pic.png"), png).unwrap();
    let text = GOOD.replace("Why.", "![A view](pic.png)");
    std::fs::write(dir.join("a.tegas"), text).unwrap();
    for name in ["one.tex", "two.tex"] {
        let made = tegas(&["export", "latex", "a.tegas", "-o", name], &dir);
        assert_eq!(status(&made), 0, "{}", out(&made));
    }
    // Another picture under the name is still not replaced.
    let copy = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("image-")
        })
        .unwrap();
    std::fs::write(&copy, b"other").unwrap();
    let made = tegas(&["export", "latex", "a.tegas", "-o", "three.tex"], &dir);
    assert_ne!(status(&made), 0);
    assert_eq!(std::fs::read(&copy).unwrap(), b"other");
}

#[test]
fn themes_as_text_and_json() {
    let dir = folder("themes");
    let listed = tegas(&["themes"], &dir);
    assert_eq!(status(&listed), 0);
    let listed = out(&listed);
    assert_eq!(listed.lines().count(), 11, "{listed}");
    assert!(listed.lines().all(|l| l.contains("released")), "{listed}");
    assert!(
        listed.contains("straventa@1.0        released  Straventa (default)"),
        "{listed}"
    );

    let own = include_str!("../../../themes/straventa@1.0.json")
        .replace("\"name\": \"straventa\"", "\"name\": \"office\"");
    fs::create_dir(dir.join("mine")).unwrap();
    fs::write(dir.join("mine/office@1.0.json"), &own).unwrap();
    let with = tegas(&["--theme-dir", "mine", "themes"], &dir);
    assert_eq!(status(&with), 0);
    assert!(
        out(&with).contains("office@1.0           custom"),
        "{}",
        out(&with)
    );

    let wrong = own.replace("\"theme-format\": 1", "\"theme-format\": 2");
    fs::write(dir.join("mine/office@1.0.json"), wrong).unwrap();
    let with = tegas(&["--theme-dir", "mine", "themes"], &dir);
    assert_eq!(status(&with), 1);
    assert!(
        out(&with).contains("office@1.0           wrong: "),
        "{}",
        out(&with)
    );

    let found = tegas(&["themes", "--format", "json", "--theme-dir", "mine"], &dir);
    assert_eq!(status(&found), 1);
    let Json::Array(all) = json::parse(&out(&found), 8).unwrap() else {
        panic!("not a list");
    };
    assert_eq!(all.len(), 12);
    for theme in all {
        let name = theme.get("name").and_then(Json::as_str).unwrap();
        let is = |key: &str, value: bool| theme.get(key) == Some(&Json::Bool(value));
        assert!(is("default", name == "straventa@1.0"), "{name}");
        assert!(is("released", name != "office@1.0"), "{name}");
        assert_eq!(
            theme.get("error") == Some(&Json::Null),
            name != "office@1.0"
        );
    }
}

#[test]
fn a_wide_formula_is_said_at_latex_export() {
    let dir = folder("latex-wide");
    let formula = |words: usize| {
        let formula = format!("[`\\text{{{}}}`]{{math:block}}", "i".repeat(words));
        GOOD.replace("Why.", &formula)
    };
    for (words, said) in [(80, true), (3, false)] {
        std::fs::write(dir.join("a.tegas"), formula(words)).unwrap();
        let made = tegas(
            &["export", "latex", "a.tegas", "--force", "-o", "a.tex"],
            &dir,
        );
        assert_eq!(status(&made), 0, "{}", out(&made));
        let err = String::from_utf8_lossy(&made.stderr);
        assert_eq!(err.contains("warning: "), said, "{err}");
    }
}

/// `new` writes the first sample that `samples.json` lists for a type and a
/// language, and each starter checks clean once the files it names are there.
#[test]
fn new_writes_the_samples() {
    let samples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance/samples");
    let list = fs::read_to_string(samples.join("samples.json")).unwrap();
    let Json::Array(list) = json::parse(&list, 8).expect("JSON") else {
        panic!("no list");
    };
    let mut seen = std::collections::BTreeSet::new();
    for entry in &list {
        let text = |key| entry.get(key).and_then(Json::as_str).expect("text");
        let (id, lang) = (text("profile"), text("language"));
        if !seen.insert((id, lang)) {
            continue;
        }
        // Its own folder, as samples may name the same files.
        let dir = folder(&format!("new-{id}-{lang}"));
        let o = tegas(&["new", id, "--lang", lang], &dir);
        assert_eq!(status(&o), 0, "{id} {lang}");
        let sample = fs::read_to_string(samples.join(text("file"))).unwrap();
        assert_eq!(out(&o), sample, "{id} {lang}");

        fs::write(dir.join("a.tegas"), &sample).unwrap();
        if let Some(Json::Array(names)) = entry.get("attachments") {
            let warned = String::from_utf8_lossy(&o.stderr).into_owned();
            for name in names.iter().filter_map(Json::as_str) {
                assert!(warned.contains(name), "{id} {lang}: {warned}");
                let path = dir.join(name);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, b"x").unwrap();
            }
        } else {
            assert!(o.stderr.is_empty(), "{id} {lang}");
        }
        let checked = tegas(&["check", "a.tegas"], &dir);
        assert_eq!(status(&checked), 0, "{id} {lang}: {}", out(&checked));
    }
    for (id, _) in tegas_core::BUILTIN_PROFILES {
        assert!(seen.iter().any(|s| s.0 == *id), "no sample for {id}");
    }
}

#[test]
fn new_files_and_refusals() {
    let dir = folder("new-file");
    let made = tegas(&["new", "invoice", "-o", "a.tegas"], &dir);
    assert_eq!(status(&made), 0);
    assert!(made.stdout.is_empty() && made.stderr.is_empty());
    let text = fs::read_to_string(dir.join("a.tegas")).unwrap();
    assert!(text.contains("profile: invoice@1.0\n") && text.contains("lang: en\n"));

    let again = tegas(&["new", "quotation", "-o", "a.tegas"], &dir);
    assert_eq!(status(&again), 2);
    assert!(String::from_utf8_lossy(&again.stderr).contains("already there"));
    assert_eq!(fs::read_to_string(dir.join("a.tegas")).unwrap(), text);

    // The only language of a type is the one that is written.
    let only = tegas(&["new", "expense-claim"], &dir);
    assert!(out(&only).contains("lang: id\n"));
    let other = tegas(&["new", "expense-claim", "--lang", "en"], &dir);
    assert_eq!(status(&other), 2);
    assert!(String::from_utf8_lossy(&other.stderr).contains("only `id`"));

    for name in ["memo", "invoice@9.0"] {
        let unknown = tegas(&["new", name], &dir);
        assert_eq!(status(&unknown), 2);
        let told = String::from_utf8_lossy(&unknown.stderr).into_owned();
        assert!(
            told.contains("The types are: acceptance-record, api, "),
            "{told}"
        );
    }
}

#[test]
fn profiles_shows_one() {
    let dir = folder("show");
    let o = tegas(&["profiles", "invoice"], &dir);
    assert_eq!(status(&o), 0);
    for line in [
        "invoice@1.0: Commercial invoice (released)",
        "  number             required; text",
        "  bank-account       required when payment-method is transfer; text",
        "  items (required, table rows: at least 1)",
        "    id                 required when kind is item, no value twice; id",
        "Signer roles: issued-by, approved-by",
        "  The total of `amount` in `items` is the same as `total`.",
    ] {
        assert!(out(&o).lines().any(|l| l == line), "{line}\n{}", out(&o));
    }

    let o = tegas(&["profiles", "uat@1.0", "--format", "json"], &dir);
    let value = json::parse(&out(&o), 16).expect("JSON");
    assert_eq!(value.get("name"), Some(&Json::str("uat@1.0")));
    let Some(Json::Array(fields)) = value.get("fields") else {
        panic!("no fields");
    };
    assert_eq!(fields[1].get("type"), Some(&Json::str("name@version")));
    let Some(Json::Array(sections)) = value.get("sections") else {
        panic!("no sections");
    };
    assert_eq!(sections[1].get("key"), Some(&Json::str("results")));

    // The newest version of your own profile, with nothing unsafe printed.
    fs::create_dir(dir.join("mine")).unwrap();
    for version in ["2.0", "10.0"] {
        let own = format!(
            r#"{{"profile-format":1,"rule-set":1,"name":"note","version":"{version}",
            "title":"Note\u001b","untagged-total":"error","rules":[]}}"#
        );
        fs::write(dir.join(format!("mine/note@{version}.json")), own).unwrap();
    }
    let o = tegas(&["--profile-dir", "mine", "profiles", "note"], &dir);
    assert!(
        out(&o).starts_with("note@10.0: Note\\u{1b} (custom)\n"),
        "{}",
        out(&o)
    );
    assert_eq!(status(&tegas(&["profiles", "note"], &dir)), 2);
    let o = tegas(&["--profile-dir", "mine", "new", "note"], &dir);
    assert_eq!(status(&o), 2);
    assert!(String::from_utf8_lossy(&o.stderr).contains("no starter for note@10.0"));

    // The hint of the plain list is not part of its output.
    let all = tegas(&["profiles"], &dir);
    assert!(!out(&all).contains("tegas profiles"));
    assert!(String::from_utf8_lossy(&all.stderr).contains("tegas profiles NAME"));
}

#[test]
fn one_error_and_the_excel_option() {
    let dir = folder("words");
    fs::write(dir.join("a.tegas"), GOOD.replace("2026-12-24", "x")).unwrap();
    let o = tegas(&["check", "a.tegas"], &dir);
    assert!(
        out(&o).ends_with("a.tegas: 1 error. 0 warnings.\n"),
        "{}",
        out(&o)
    );

    fs::write(dir.join("b.tegas"), GOOD).unwrap();
    let o = tegas(&["export", "xlsx", "b.tegas", "-o", "b.xlsx"], &dir);
    assert_eq!(status(&o), 2);
    let told = String::from_utf8_lossy(&o.stderr).into_owned();
    assert!(
        told.contains("Ask for tables only with --tables-only,"),
        "{told}"
    );
}

#[test]
fn export_says_where_a_character_is_that_the_pdf_fonts_do_not_have() {
    let dir = folder("glyph");
    let source = format!("{GOOD}\nThe word \u{4e2d}.\n");
    fs::write(dir.join("a.tegas"), &source).unwrap();
    let o = tegas(&["export", "pdf", "a.tegas", "-o", "a.pdf"], &dir);
    let said = String::from_utf8(o.stderr.clone()).expect("UTF-8");
    assert_eq!(status(&o), 2, "{said}");
    let line = source.lines().count();
    let wanted = format!("a.tegas:{line}:10: The PDF fonts do not have the character U+4E2D.");
    assert!(said.contains(&wanted), "{wanted}\n{said}");
    assert!(!dir.join("a.pdf").exists());
    let o = tegas(&["export", "latex", "a.tegas", "-o", "a.tex"], &dir);
    let said = String::from_utf8(o.stderr.clone()).expect("UTF-8");
    assert_eq!(status(&o), 2, "{said}");
    let wanted = format!("a.tegas:{line}:10: The LaTeX export cannot show");
    assert!(said.contains(&wanted), "{wanted}\n{said}");
    assert!(!dir.join("a.tex").exists());
    let html = tegas(&["export", "html", "a.tegas", "-o", "a.html"], &dir);
    assert_eq!(status(&html), 0);
}

#[test]
fn profiles_shows_the_words_for_values() {
    let dir = folder("profile-words");
    let profile = r#"{"profile-format": 2, "rule-set": 1, "name": "goods", "version": "1.0",
      "title": "Goods", "untagged-total": "error", "enums": {"state": ["good"]},
      "words": {"id": {"state": {"good": "Baik"}}}, "rules": []}"#;
    fs::write(dir.join("goods@1.0.json"), profile).unwrap();
    let o = tegas(&["profiles", "goods", "--profile-dir", "."], &dir);
    let said = String::from_utf8(o.stdout.clone()).expect("UTF-8");
    assert_eq!(status(&o), 0, "{said}");
    assert!(said.contains("state (id): good = Baik"), "{said}");
    let json = [
        "profiles",
        "goods",
        "--profile-dir",
        ".",
        "--format",
        "json",
    ];
    let o = tegas(&json, &dir);
    let said = String::from_utf8(o.stdout.clone()).expect("UTF-8");
    assert!(said.contains("\"Baik\""), "{said}");
}
