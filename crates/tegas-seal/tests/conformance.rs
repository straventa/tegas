//! Runs `conformance/seal`. It reads only those files, like any other program.

use std::path::PathBuf;
use tegas_core::json::{self, Json};
use tegas_seal::*;

fn folder() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../conformance/seal")
}

fn read(path: &str) -> Vec<u8> {
    std::fs::read(folder().join(path)).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn read_json(path: &str) -> Json {
    json::parse(std::str::from_utf8(&read(path)).unwrap(), 16).unwrap()
}

fn list(json: &Json, name: &str) -> Vec<String> {
    match json.get(name) {
        Some(Json::Array(items)) => items
            .iter()
            .map(|i| i.as_str().unwrap().to_string())
            .collect(),
        other => panic!("{name}: {other:?}"),
    }
}

/// Gives the PDFs that the case says the engine makes.
struct Engine {
    version: String,
    released: Vec<String>,
    same_bytes: Vec<String>,
    /// `None` if the engine fails.
    pdf: Option<Vec<u8>>,
    made: Option<Vec<u8>>,
}

impl Engine {
    fn new(json: &Json) -> Engine {
        let text = |name: &str| json.get(name).and_then(Json::as_str);
        Engine {
            version: text("version").unwrap().into(),
            released: list(json, "released"),
            same_bytes: match json.get("same-bytes") {
                Some(_) => list(json, "same-bytes"),
                None => Vec::new(),
            },
            pdf: text("pdf").map(read),
            made: text("final").map(read),
        }
    }
}

/// A `Renderer` must lend its versions as `&[&str]`.
struct Lent<'a>(&'a Engine, Vec<&'a str>, Vec<&'a str>);

impl Renderer for Lent<'_> {
    fn version(&self) -> &str {
        &self.0.version
    }

    fn released(&self) -> &[&str] {
        &self.1
    }

    fn same_bytes(&self) -> &[&str] {
        &self.2
    }

    fn render(&self, _: &RenderInput) -> std::result::Result<Vec<u8>, String> {
        self.0.pdf.clone().ok_or("the engine fails".into())
    }

    fn add_signature_page(
        &self,
        _: &[u8],
        _: &SignaturePage,
        _: Option<&[u8]>,
    ) -> std::result::Result<Vec<u8>, String> {
        self.0
            .made
            .clone()
            .ok_or("the case has no final PDF".into())
    }
}

fn lend(all: &[String]) -> Vec<&str> {
    all.iter().map(String::as_str).collect()
}

#[test]
fn cases() {
    let mut names: Vec<String> = std::fs::read_dir(folder().join("cases"))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert!(names.len() > 80, "only {} cases", names.len());
    let mut faults = Vec::new();
    for name in names {
        let case = read_json(&format!("cases/{name}/case.json"));
        let expected = read_json(&format!("cases/{name}/expected.json"));
        let text = |name: &str| case.get(name).and_then(Json::as_str);
        let trusted = TrustedList::parse(&read(text("trusted").unwrap())).unwrap();
        let keys = KeyList::parse(&read(text("keys").unwrap())).unwrap();
        let engine = case
            .get("engine")
            .filter(|e| **e != Json::Null)
            .map(Engine::new);
        let lent = engine
            .as_ref()
            .map(|e| Lent(e, lend(&e.released), lend(&e.same_bytes)));
        let mut roots = Roots::default();
        for (usage, name) in [
            (RootUse::Timestamp, "timestamp"),
            (RootUse::EMeterai, "e-meterai"),
            (RootUse::Certified, "certified"),
        ] {
            for path in list(case.get("roots").unwrap(), name) {
                roots.add(usage, &path, &read(&path)).unwrap();
            }
        }
        let others: Vec<(String, Vec<u8>)> = list(&case, "others")
            .into_iter()
            .map(|p| (p.clone(), read(&p)))
            .collect();
        let others: Vec<(&str, &[u8])> = others
            .iter()
            .map(|(name, bytes)| (name.as_str(), bytes.as_slice()))
            .collect();
        let final_pdf = text("final").map(read);
        let report = verify(
            &read(text("sealed").unwrap()),
            &VerifyOptions {
                trusted: &trusted,
                keys: &keys,
                now: time::from_text(text("now").unwrap()).unwrap(),
                renderer: lent.as_ref().map(|l| l as &dyn Renderer),
                roots: &roots,
                final_pdf: final_pdf.as_deref(),
                others: &others,
                expect_author: text("expect-author"),
                require_profile: text("require-profile"),
            },
        );
        let mut codes: Vec<String> = report.problems.iter().map(|p| p.code.to_string()).collect();
        codes.sort();
        let out = report.to_json();
        let mut wrong = Vec::new();
        if codes != list(&expected, "codes") {
            wrong.push(format!("codes {codes:?}"));
        }
        if out.get("exit-code") != expected.get("exit-code") {
            wrong.push(format!("exit code {}", report.exit_code()));
        }
        let Some(Json::Object(fields)) = expected.get("fields") else {
            panic!("{name}: no fields")
        };
        for (field, value) in fields {
            if out.get(field) != Some(value) {
                wrong.push(format!("{field} {:?}", out.get(field)));
            }
        }
        if !wrong.is_empty() {
            faults.push(format!(
                "{name}: {}\n{}",
                wrong.join("; "),
                report.to_text()
            ));
        }
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

#[test]
fn lists() {
    let Json::Array(rows) = read_json("lists.json") else {
        panic!("not a list")
    };
    for row in rows {
        let text = |name: &str| row.get(name).and_then(Json::as_str);
        let (from, bytes) = (text("from").unwrap_or(""), text("text").unwrap().as_bytes());
        let code = match text("kind").unwrap() {
            "company-file" => CompanyFile::parse(from, bytes).err(),
            "trusted-list" => TrustedList::parse(bytes).err(),
            "key-list" => KeyList::parse(bytes).err(),
            "key-set" => KeyList::default().observe(from, bytes, 1_798_106_400).err(),
            "discovery" => read_discovery(from, bytes).err(),
            other => panic!("{other}"),
        }
        .map(|p| p.code.to_string());
        assert_eq!(code.as_deref(), text("code"), "{:?}", text("about"));
    }
}

#[test]
fn parts() {
    let json = read_json("parts.json");
    let text = |name: &str| json.get(name).and_then(Json::as_str).unwrap();
    let bytes = |name: &str| -> Vec<u8> {
        (0..text(name).len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&text(name)[i..i + 2], 16).unwrap())
            .collect()
    };
    let record = text("record").as_bytes();
    assert_eq!(PAYLOAD_TYPE, text("payload-type"));
    assert_eq!(pae(PAYLOAD_TYPE, record), text("pae").as_bytes());
    assert_eq!(Record::parse(record).unwrap().to_bytes(), record);
    let key: [u8; 32] = bytes("public-key").try_into().unwrap();
    let salt: [u8; 32] = bytes("salt").try_into().unwrap();
    assert_eq!(login_nonce(&key, &salt, record), text("nonce"));
    let signature: [u8; 64] = bytes("signature").try_into().unwrap();
    assert_eq!(
        stamped_hash(&signature, text("token")).to_vec(),
        bytes("stamped-hash")
    );

    let source = text("page-code-source").as_bytes();
    let report = tegas_core::check(
        source,
        &tegas_core::Options {
            profiles: &tegas_core::builtin_profile,
            attachments: &[text("page-code-file-name").to_string()],
            baseline: None,
        },
    );
    let files = [(
        text("page-code-file-name").to_string(),
        text("page-code-file").as_bytes().to_vec(),
    )]
    .into();
    let hash = tegas_core::page_code::page_code(
        source,
        &report,
        &|_| Some(text("page-code-profile").as_bytes().to_vec()),
        text("page-code-theme-id"),
        text("page-code-theme").as_bytes(),
        &files,
    )
    .unwrap();
    assert_eq!(hash.to_vec(), bytes("page-code-hash"));
    assert_eq!(
        tegas_core::page_code::printed(&hash),
        text("page-code-printed")
    );
    assert_eq!(
        tegas_core::page_code::payload(&hash, 2, 5),
        text("page-code-payload")
    );

    // CRLF line ends, a table that is not padded and two files whose names
    // differ by case, so the check has errors, but the hash is defined.
    let source = text("page-two-source").as_bytes();
    assert_eq!(
        tegas_core::format(source).unwrap(),
        text("page-two-standard")
    );
    let files = [("b.png", "page-two-lower"), ("B.png", "page-two-upper")]
        .map(|(name, key)| (name.to_string(), text(key).as_bytes().to_vec()))
        .into();
    let report = tegas_core::check(
        source,
        &tegas_core::Options {
            profiles: &tegas_core::builtin_profile,
            attachments: &["b.png".to_string(), "B.png".to_string()],
            baseline: None,
        },
    );
    let hash = tegas_core::page_code::page_code(
        source,
        &report,
        &|_| Some(text("page-code-profile").as_bytes().to_vec()),
        text("page-code-theme-id"),
        text("page-code-theme").as_bytes(),
        &files,
    )
    .unwrap();
    assert_eq!(hash.to_vec(), bytes("page-two-hash"));
}

/// Every code in the spec is one of the crate, with the same words.
#[test]
fn codes_fit_the_spec() {
    let spec = std::fs::read_to_string(folder().join("../../spec/SEAL.md")).unwrap();
    let rows: Vec<&str> = spec
        .lines()
        .filter(|l| {
            l.strip_prefix("| S")
                .is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit()))
        })
        .collect();
    let want: Vec<String> = CODES
        .iter()
        .map(|(code, name, outcome, about)| {
            format!(
                "| {code} | {name} | {} | {about} |",
                outcome.name().replace('-', " ")
            )
        })
        .collect();
    assert_eq!(rows, want);
    for domain in PUBLIC_MAIL_DOMAINS {
        assert!(spec.contains(&format!("`{domain}`")), "{domain}");
    }
}
