//! The PDF bytes that released engines made. This one says that it makes the
//! same ones (SEAL section 12.1), so each `golden/engine-VERSION.sha256` is
//! frozen: no test writes it, `TEGAS_BLESS` does not either, and no line is added
//! for a new sample or theme. A hash that differs means that a sealed file of
//! that version would no longer verify.

use std::collections::BTreeMap;

use tegas_seal::{PageLine, RenderInput, Renderer, SignaturePage as Sheet};

use crate::engine::{hex, Engine};

#[path = "../../tegas-render/tests/common/cases.rs"]
#[allow(dead_code)]
mod cases;

/// The version, its list, and the number of samples in it. Every list was made
/// with the code of the git tag `engine-VERSION`.
const FROZEN: &[(&str, &str, usize)] = &[
    (
        "0.2.0",
        include_str!("../tests/golden/engine-0.2.0.sha256"),
        38,
    ),
    (
        "0.3.0",
        include_str!("../tests/golden/engine-0.3.0.sha256"),
        45,
    ),
];

/// A document of type `blank@1.0` around `body`.
fn blank(title: &str, body: &str) -> String {
    format!("---\nformat: 1\nprofile: blank@1.0\ntitle: {title}\n---\n\n{body}")
}

fn made(theme_id: &str, source: &str, files: &BTreeMap<String, Vec<u8>>) -> Vec<u8> {
    let profile_id = source
        .lines()
        .find_map(|line| line.strip_prefix("profile: "))
        .expect("the document names a profile");
    let profile = match profile_id {
        "blank@1.0" => include_bytes!("../../../conformance/profiles/blank@1.0.json").to_vec(),
        id => tegas_core::builtin_profile(id).expect("a released profile"),
    };
    Engine
        .render(&RenderInput {
            source: source.as_bytes(),
            profile_id,
            profile: &profile,
            theme_id,
            theme: tegas_theme::builtin_theme(theme_id).expect("a released theme"),
            attachments: files,
        })
        .unwrap_or_else(|why| panic!("{theme_id}: {why}"))
}

/// The pages of a signature, and the sealed file when `attach` holds it.
fn signed(engine: &str, base: &[u8], attach: Option<&[u8]>) -> Vec<u8> {
    let line = |decision: &str, name: &str| PageLine {
        name: name.into(),
        email: "rina@client.example".into(),
        provider: "https://login.example".into(),
        decision: decision.into(),
        time: "2026-12-24T09:30:00Z".into(),
    };
    let page = Sheet {
        title: "Signatures (preview)".into(),
        statement: "0123456789abcdef".repeat(4),
        source: "fedcba9876543210".repeat(4),
        engine: engine.into(),
        author: line("Author sealed", "Budi Contoh"),
        signers: vec![line("Signed", "Rina Contoh")],
        notes: vec!["PDF readers do not show these as PDF signatures.".into()],
    };
    Engine.add_signature_page(base, &page, attach).unwrap()
}

/// The output that a line of the frozen list of `engine` names.
fn output(engine: &str, name: &str) -> Vec<u8> {
    let theme = tegas_theme::DEFAULT_THEME;
    let none = BTreeMap::new();
    let plain = |title: &str, body: &str| made(theme, &blank(title, body), &none);
    match name {
        "signature-page" => signed(engine, &plain("A", "Body.\n"), None),
        "final" => signed(
            engine,
            &plain("A", "Body.\n"),
            Some(b"a made-up sealed file"),
        ),
        "formula" => made(theme, &cases::maths_document(), &none),
        // Letters that no font holds ready-made, so the shaper builds them.
        "marks" => plain(
            "Marks \u{1fa}",
            "## \u{1e14}\n\nA\u{1e7b} \u{1fa} \u{1e14} \u{1e7b}.\n\n`\u{1fa}`\n",
        ),
        // Too many columns for an upright page.
        "landscape" => {
            let head: String = (0..10).map(|i| format!(" C{i} {{money}} |")).collect();
            let rules = "---|".repeat(10);
            let row = " IDR 1250000000 |".repeat(10);
            plain("Wide", &format!("|{head}\n|{rules}\n|{row}\n"))
        }
        "picture" => made(
            theme,
            &blank("Picture", "![A screen](screen.png)\n"),
            &cases::attachments(&["screen.png"]),
        ),
        _ => {
            let (theme, sample) = name.split_once('/').expect("theme/sample");
            let (_, text, files) = cases::SAMPLES
                .iter()
                .find(|(n, _, _)| *n == sample)
                .expect("a sample of the list is gone");
            made(theme, text, &cases::attachments(files))
        }
    }
}

#[test]
fn the_bytes_of_released_engines_stay_the_same() {
    let versions: Vec<&str> = FROZEN.iter().map(|(version, ..)| *version).collect();
    assert_eq!(
        versions,
        Engine.same_bytes(),
        "a version has no frozen list"
    );
    let mut work: Vec<(&str, &str)> = Vec::new();
    for (version, list, samples) in FROZEN {
        // Each sample in 11 themes, and 6 more.
        let lines = list.lines().map(|line| (*version, line));
        assert_eq!(
            lines.clone().count(),
            samples * 11 + 6,
            "the frozen list of {version} is not whole"
        );
        work.extend(lines);
    }
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let wrong: Vec<String> = std::thread::scope(|scope| {
        let parts: Vec<_> = work
            .chunks(work.len().div_ceil(threads))
            .map(|part| {
                scope.spawn(move || {
                    part.iter()
                        .filter_map(|(version, line)| {
                            let (hash, name) = line.split_once("  ").expect("hash and name");
                            let now = hex(&output(version, name));
                            (now != hash).then(|| format!("{version}: {now}  {name}"))
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        parts.into_iter().flat_map(|w| w.join().unwrap()).collect()
    });
    assert!(
        wrong.is_empty(),
        "these PDFs are not the ones of the released engine:\n{}",
        wrong.join("\n")
    );
}
