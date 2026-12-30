//! The editor: check, standard form, preview and export of a `.tegas` text.

use std::collections::BTreeMap;

use wasm_bindgen::prelude::wasm_bindgen;

use tegas_core::diag::Severity;
use tegas_core::json::Json;
use tegas_core::{Options, Report};
use tegas_theme::Theme;

use crate::{error, export};

/// The bytes of the profile `name@version`: an attached file
/// `name@version.json`, or else a released one, as `--profile-dir` does.
fn profile_of(files: &BTreeMap<String, Vec<u8>>, id: &str) -> Option<Vec<u8>> {
    let own = files.get(&format!("{id}.json")).cloned();
    own.or_else(|| tegas_core::builtin_profile(id))
}

/// `names` is one attached file name on each line. `files` holds the bytes of
/// the attached files that may be profiles.
fn check_with(source: &[u8], names: &str, files: &BTreeMap<String, Vec<u8>>) -> Report {
    let names: Vec<String> = names.lines().map(String::from).collect();
    let profiles = |id: &str| profile_of(files, id);
    tegas_core::check(
        source,
        &Options {
            profiles: &profiles,
            attachments: &names,
            baseline: None,
        },
    )
}

/// The diagnostics, the blocks that can be exported, the number of errors and
/// the names of the files that the document points at.
#[wasm_bindgen]
pub fn check(source: &[u8], names: &str) -> String {
    Preview::new().check(source, names)
}

fn answer(report: Report) -> String {
    let diagnostics = report.diagnostics.iter().map(|d| d.to_json()).collect();
    let blocks = export::list(&report)
        .into_iter()
        .map(|b| {
            Json::Object(vec![
                ("id".into(), Json::str(b.id)),
                ("title".into(), Json::str(b.title)),
                ("line".into(), Json::num(b.line)),
                (
                    "formats".into(),
                    Json::Array(b.formats.iter().map(|f| Json::str(*f)).collect()),
                ),
            ])
        })
        .collect();
    let files = report.document.iter().flat_map(|d| d.referenced_files());
    Json::Object(vec![
        ("files".into(), Json::Array(files.map(Json::str).collect())),
        ("diagnostics".into(), Json::Array(diagnostics)),
        ("blocks".into(), Json::Array(blocks)),
        (
            "errors".into(),
            Json::num(
                report
                    .diagnostics
                    .iter()
                    .filter(|d| d.severity == Severity::Error)
                    .count(),
            ),
        ),
    ])
    .to_compact()
}

/// The standard form. This makes every safe fix.
#[wasm_bindgen]
pub fn format(source: &[u8]) -> Result<String, String> {
    tegas_core::format(source).map_err(|_| {
        error(
            None,
            "The safe fixes cannot run while a line has a syntax error. Fix that line first.",
        )
    })
}

/// The released styles as a JSON list of `id` and `title`, the default first.
#[wasm_bindgen]
pub fn styles() -> String {
    let all = tegas_theme::BUILTIN_THEMES
        .iter()
        .filter_map(|(id, bytes)| {
            let theme = Theme::parse(id, bytes).ok()?;
            Some(Json::Object(vec![
                ("id".into(), Json::str(*id)),
                ("title".into(), Json::str(theme.title)),
            ]))
        });
    Json::Array(all.collect()).to_compact()
}

const BROKEN_FRONT: &str = "The front matter cannot be read. Fix the lines between the two `---`.";

/// The style a text names, or the default one. An error if the front matter
/// cannot be read.
#[wasm_bindgen]
pub fn style_of(source: &str) -> Result<String, String> {
    let named = tegas_core::front_value_of(source, "theme");
    let named = named.map_err(|_| error(None, BROKEN_FRONT))?;
    Ok(named.unwrap_or_else(|| tegas_theme::DEFAULT_THEME.to_string()))
}

/// The text with `theme: id`. Only that line changes or is added, after `lang`
/// or else `title`. The default style adds no line.
#[wasm_bindgen]
pub fn set_theme(source: &str, id: &str) -> Result<String, String> {
    if tegas_theme::builtin_theme(id).is_none() {
        return Err(error(None, "This page knows only the built-in themes."));
    }
    let broken = |_| error(None, BROKEN_FRONT);
    let named = tegas_core::front_value_of(source, "theme").map_err(broken)?;
    if named.is_none() && id == tegas_theme::DEFAULT_THEME {
        return Ok(source.to_string());
    }
    tegas_core::set_front_value(source, "theme", id, &["lang", "title"]).map_err(broken)
}

/// One HTML page of a document without errors. Images and own profiles are the
/// attached files.
#[wasm_bindgen]
pub struct Preview {
    names: BTreeMap<String, Vec<u8>>,
}

#[wasm_bindgen]
impl Preview {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Preview {
        Preview {
            names: BTreeMap::new(),
        }
    }

    pub fn attach(&mut self, name: String, bytes: Vec<u8>) {
        self.names.insert(name, bytes);
    }

    pub fn html(&self, source: &[u8]) -> Result<String, String> {
        let (report, theme, ..) = self.open(source)?;
        tegas_render::render_html(&report, &theme, &self.names)
            .map_err(|e| error(None, &e.to_string()))
    }

    /// The fonts of the style of this text that the HTML does not carry, one on
    /// each line. The page loads them, or says that another font is shown.
    pub fn left_out(&self, source: &[u8]) -> Result<String, String> {
        let (_, theme, ..) = self.open(source)?;
        Ok(tegas_render::fonts_left_out(&theme).join("\n"))
    }

    /// As `check`, with the attached profile files.
    pub fn check(&self, source: &[u8], names: &str) -> String {
        answer(check_with(source, names, &self.names))
    }

    /// As `export_block`, with the attached profile files.
    pub fn export_block(
        &self,
        source: &[u8],
        names: &str,
        block: &str,
        format: &str,
        allow: &str,
    ) -> Result<Vec<u8>, String> {
        let allow: Vec<_> = allow
            .lines()
            .filter_map(tegas_data::Loss::from_name)
            .collect();
        let report = check_with(source, names, &self.names);
        let profiles = |id: &str| profile_of(&self.names, id);
        export::export(source, names, &profiles, report, block, format, &allow)
            .map_err(|e| error(None, &e))
    }

    /// The whole document as `pdf`, `docx`, `md` or `latex`. LaTeX with
    /// pictures is a zip of the .tex file and the pictures. Only the module with
    /// the PDF engine makes a PDF.
    pub fn document(&self, source: &[u8], format: &str) -> Result<Vec<u8>, String> {
        let (report, theme, id, bytes) = self.open(source)?;
        let fail = |e: tegas_render::RenderError| error(None, &e.to_string());
        match format {
            "pdf" => self.pdf(source, &report, &theme, (&id, bytes)),
            "docx" => {
                let files: Vec<_> = self.names.clone().into_iter().collect();
                let profiles = |id: &str| profile_of(&self.names, id);
                let options = tegas_office::ExportOptions {
                    profiles: &profiles,
                    files: &files,
                    ..Default::default()
                };
                tegas_office::export_docx(source, &options).map_err(|e| error(None, &e.message))
            }
            "md" => tegas_render::render_markdown(&report, &theme)
                .map(String::into_bytes)
                .map_err(fail),
            "latex" => {
                let made = tegas_render::render_latex(&report, &theme, &self.names)
                    .map_err(|e| error(None, &tegas_render::why_not_made(source, &e)))?;
                if made.files.is_empty() {
                    return Ok(made.tex.into_bytes());
                }
                let mut parts = vec![("document.tex".to_string(), made.tex.into_bytes())];
                parts.extend(made.files);
                tegas_office::zip::write(&parts).map_err(|e| error(None, &e.message))
            }
            _ => Err(error(None, "That format is not known.")),
        }
    }
}

impl Preview {
    /// The same call as `tegas export pdf`, so the bytes are the same.
    #[cfg(feature = "engine")]
    fn pdf(
        &self,
        source: &[u8],
        report: &Report,
        theme: &Theme,
        (id, bytes): (&str, &[u8]),
    ) -> Result<Vec<u8>, String> {
        let profiles = |id: &str| profile_of(&self.names, id);
        let stamp = crate::engine::page_stamp(source, report, &profiles, id, bytes, &self.names);
        tegas_render::render_pdf(report, theme, &self.names, &stamp)
            .map_err(|e| error(None, &tegas_render::why_not_made(source, &e)))
    }

    #[cfg(not(feature = "engine"))]
    fn pdf(&self, _: &[u8], _: &Report, _: &Theme, _: (&str, &[u8])) -> Result<Vec<u8>, String> {
        Err(error(None, "The PDF needs the PDF engine."))
    }

    /// The checked document and its theme, with the theme's name and bytes.
    fn open(&self, source: &[u8]) -> Result<(Report, Theme, String, &'static [u8]), String> {
        let names: Vec<&str> = self.names.keys().map(String::as_str).collect();
        let report = check_with(source, &names.join("\n"), &self.names);
        let id = report
            .document
            .as_ref()
            .and_then(|d| d.front_value("theme"))
            .unwrap_or(tegas_theme::DEFAULT_THEME);
        let bytes = tegas_theme::builtin_theme(id)
            .ok_or_else(|| error(None, "This page knows only the built-in themes."))?;
        let theme = Theme::parse(id, bytes).map_err(|e| error(None, &e.to_string()))?;
        let id = id.to_string();
        Ok((report, theme, id, bytes))
    }
}

/// One block as a file. `allow` names accepted losses, one on each line.
#[wasm_bindgen]
pub fn export_block(
    source: &[u8],
    names: &str,
    block: &str,
    format: &str,
    allow: &str,
) -> Result<Vec<u8>, String> {
    Preview::new().export_block(source, names, block, format, allow)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "---\nformat: 1\nprofile: blank@1.0\ntitle: T\nlang: en\nextra: kept\n---\n\ntheme: in the body\n";

    fn set(text: &str, id: &str) -> String {
        set_theme(text, id).unwrap()
    }

    #[test]
    fn an_attached_profile_file_is_used_for_check_and_exports() {
        const OWN: &[u8] = include_bytes!("../../../conformance/profiles/blank@1.0.json");
        const DOC: &[u8] = b"---\nformat: 1\nprofile: blank@1.0\ntitle: T\nlang: en\n---\n\n\
            ## Items\n\n| Item {text} |\n|---|\n| A |\n";
        let mut preview = Preview::new();
        assert!(preview
            .check(DOC, "")
            .contains("The profile `blank@1.0` is not known"));
        preview.attach("blank@1.0.json".into(), OWN.to_vec());
        let checked = preview.check(DOC, "blank@1.0.json");
        assert!(checked.contains(r#""errors":0"#), "{checked}");
        preview.html(DOC).unwrap();
        for format in ["docx", "md", "latex"] {
            preview.document(DOC, format).unwrap();
        }
        let sheet = preview.export_block(DOC, "blank@1.0.json", "table:0", "xlsx", "");
        assert!(sheet.unwrap().starts_with(b"PK"));
        // A changed copy of a released profile is refused.
        let mut preview = Preview::new();
        preview.attach("record@1.0.json".into(), b"{}".to_vec());
        let doc = String::from_utf8_lossy(DOC).replace("blank@1.0", "record@1.0");
        let checked = preview.check(doc.as_bytes(), "");
        assert!(
            checked.contains("changed copy of a released profile"),
            "{checked}"
        );
    }

    #[test]
    fn latex_names_the_line_of_a_character_that_it_lacks() {
        let text = "---\nformat: 1\nprofile: record@1.0\ntitle: T\nlang: en\ndate: 2026-12-07\n\
             owner: Ana\nstatus: accepted\n---\n\n## Context\n\nA \u{1f600}\n\n## Decision\n\nB.\n\n\
             ## Consequences\n\nC.\n";
        let why = Preview::new()
            .document(text.as_bytes(), "latex")
            .unwrap_err();
        assert!(why.contains("line 13, column 3"), "{why}");
    }

    #[test]
    fn only_the_theme_line_changes_or_is_added() {
        let formal = set(TEXT, "formal@1.0");
        assert_eq!(
            formal,
            TEXT.replace("lang: en\n", "lang: en\ntheme: formal@1.0\n")
        );
        assert_eq!(style_of(&formal).unwrap(), "formal@1.0");
        // Twice in a row, and back to the default, which then stays written.
        assert_eq!(set(&formal, "formal@1.0"), formal);
        let paper = set(&formal, "paper@1.0");
        assert_eq!(paper, formal.replace("formal@1.0", "paper@1.0"));
        assert_eq!(
            set(&paper, "straventa@1.0"),
            formal.replace("formal@1.0", "straventa@1.0")
        );
    }

    #[test]
    fn the_default_style_adds_no_line() {
        assert_eq!(set(TEXT, "straventa@1.0"), TEXT);
        assert_eq!(style_of(TEXT).unwrap(), "straventa@1.0");
    }

    #[test]
    fn without_lang_the_line_follows_the_title() {
        let text = TEXT.replace("lang: en\n", "");
        assert_eq!(
            set(&text, "bold@1.0"),
            text.replace("title: T\n", "title: T\ntheme: bold@1.0\n")
        );
    }

    #[test]
    fn line_endings_a_byte_order_mark_and_spaces_stay() {
        let text = format!("\u{feff}{}", TEXT.replace('\n', "\r\n"));
        let formal = set(&text, "formal@1.0");
        assert_eq!(
            formal,
            text.replace("lang: en\r\n", "lang: en\r\ntheme: formal@1.0\r\n")
        );
        let spaced = TEXT.replace("lang: en\n", "theme:   office@1.0  \nlang: en\n");
        assert_eq!(style_of(&spaced).unwrap(), "office@1.0");
        assert_eq!(
            set(&spaced, "form@1.0"),
            spaced.replace("office@1.0", "form@1.0")
        );
    }

    #[test]
    fn a_front_matter_that_cannot_be_read_is_not_changed() {
        for text in [
            "",
            "Text\n",
            "---\ntitle: T\n",
            "---\ntitle T\n---\n",
            "---\ntitle: T\ntitle: U\n---\n",
        ] {
            assert!(set_theme(text, "formal@1.0").is_err(), "{text:?}");
            assert!(style_of(text).is_err(), "{text:?}");
        }
        assert!(set_theme(TEXT, "office@1.0").is_err());
    }

    /// The HTML carries each font of the style, or the page is told its name.
    #[test]
    fn every_font_is_carried_or_named() {
        for (id, bytes) in tegas_theme::BUILTIN_THEMES {
            let text = set(
                include_str!("../../../conformance/samples/contract-software-en.tegas"),
                id,
            );
            let preview = Preview::new();
            let html = preview.html(text.as_bytes()).unwrap();
            let left = preview.left_out(text.as_bytes()).unwrap();
            let theme = Theme::parse(id, bytes).unwrap();
            for font in [&theme.text_font, &theme.code_font, &theme.heading_font] {
                let carried = html.contains(&format!("@font-face{{font-family:\"{font}\""));
                let named = left.lines().any(|name| name == font);
                assert!(carried != named, "{id}: {font}");
            }
        }
    }

    #[test]
    fn the_whole_document_as_word_and_pdf() {
        let source = include_bytes!("../../../conformance/samples/quotation-booking-en.tegas");
        let preview = Preview::new();
        let word = preview.document(source, "docx").unwrap();
        assert!(word.starts_with(b"PK"));
        #[cfg(not(feature = "engine"))]
        assert!(preview
            .document(source, "pdf")
            .unwrap_err()
            .contains("needs the PDF engine"));
        #[cfg(feature = "engine")]
        {
            let (report, theme, ..) = preview.open(source).unwrap();
            let stamp = crate::engine::stamp(crate::engine::hex(source));
            let command =
                tegas_render::render_pdf(&report, &theme, &Default::default(), &stamp).unwrap();
            assert_eq!(preview.document(source, "pdf").unwrap(), command);
        }
    }

    #[test]
    fn the_styles_are_the_released_themes() {
        let Ok(Json::Array(all)) = tegas_core::json::parse(&styles(), 4) else {
            panic!("not a list");
        };
        assert_eq!(all.len(), tegas_theme::BUILTIN_THEMES.len());
        assert_eq!(
            all[0].get("id").and_then(Json::as_str),
            Some("straventa@1.0")
        );
    }
}
