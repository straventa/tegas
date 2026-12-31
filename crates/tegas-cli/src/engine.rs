//! The PDF engine that the sealing crate uses, made from the render crate.

use sha2::{Digest, Sha256};
use tegas_render::{Attachments, SignaturePage, Stamp};
use tegas_seal::{PageLine, RenderInput, Renderer};
use tegas_theme::Theme;

/// Every engine version that was released, oldest first. Only add to the end: a
/// version that is not here counts as made up (S3008), not as older (S3007).
/// S3007 names the git tag of an older version, so first push the tag
/// `engine-VERSION` on the last commit that has the version you add to.
const RELEASED: &[&str] = &["0.1.1", "0.2.0", "0.3.0", "0.4.0"];

/// The released versions whose PDFs this one makes byte for byte the same, so
/// that their sealed files are still checked (SEAL section 12.1). The frozen
/// test holds 0.2.0 to it.
const SAME_BYTES: &[&str] = &["0.2.0", "0.3.0"];

/// The engine version written into sealed files. A test pins the render crate to
/// it: add a version to `RELEASED` whenever `tegas_render::engine_version` changes.
pub const VERSION: &str = RELEASED[RELEASED.len() - 1];

pub struct Engine;

/// Every PDF has the date 1980-01-01 (SEAL section 5).
pub fn stamp(id: String) -> Stamp {
    Stamp {
        year: 1980,
        month: 1,
        day: 1,
        hour: 0,
        minute: 0,
        second: 0,
        id,
        page_code: None,
    }
}

/// The stamp of a PDF of `source`, with the page code if the document asks for
/// one. `profiles` gives the bytes of a profile, `theme` those of the theme.
pub fn page_stamp(
    source: &[u8],
    report: &tegas_core::Report,
    profiles: &dyn Fn(&str) -> Option<Vec<u8>>,
    theme_id: &str,
    theme: &[u8],
    files: &Attachments,
) -> Stamp {
    let page_code =
        tegas_core::page_code::page_code(source, report, profiles, theme_id, theme, files);
    Stamp {
        page_code,
        ..stamp(hex(source))
    }
}

pub fn hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

impl Renderer for Engine {
    fn version(&self) -> &str {
        VERSION
    }

    fn released(&self) -> &[&str] {
        RELEASED
    }

    fn same_bytes(&self) -> &[&str] {
        SAME_BYTES
    }

    fn render(&self, input: &RenderInput) -> Result<Vec<u8>, String> {
        let names: Vec<String> = input.attachments.keys().cloned().collect();
        let profiles = |id: &str| (id == input.profile_id).then(|| input.profile.to_vec());
        // Sealing and `verify` have judged the profile. This also reads the one
        // that an older file gave a name that is released now.
        let report = tegas_core::check_sealed(
            input.source,
            &tegas_core::Options {
                profiles: &profiles,
                attachments: &names,
                baseline: None,
            },
        );
        let theme = Theme::parse(input.theme_id, input.theme).map_err(|e| e.to_string())?;
        let attachments: &Attachments = input.attachments;
        let stamp = page_stamp(
            input.source,
            &report,
            &profiles,
            input.theme_id,
            input.theme,
            attachments,
        );
        tegas_render::render_pdf(&report, &theme, attachments, &stamp).map_err(|e| e.to_string())
    }

    fn add_signature_page(
        &self,
        base: &[u8],
        page: &tegas_seal::SignaturePage,
        attach: Option<&[u8]>,
    ) -> Result<Vec<u8>, String> {
        let id = tegas_theme::DEFAULT_THEME;
        let bytes = tegas_theme::builtin_theme(id).ok_or("the default theme is missing")?;
        let theme = Theme::parse(id, bytes).map_err(|e| e.to_string())?;
        let row = |line: &PageLine| {
            vec![
                line.decision.clone(),
                line.name.clone(),
                line.email.clone(),
                line.provider.clone(),
                line.time.clone(),
            ]
        };
        let sheet = SignaturePage {
            title: page.title.clone(),
            lang: Some("en".into()),
            intro: Vec::new(),
            columns: [
                "Decision",
                "Name (entered by the author)",
                "Email",
                "Login provider",
                "Time in the login token",
            ]
            .map(String::from)
            .to_vec(),
            rows: std::iter::once(&page.author)
                .chain(&page.signers)
                .map(row)
                .collect(),
            facts: vec![
                ("Statement".into(), page.statement.clone()),
                ("Engine".into(), page.engine.clone()),
            ],
            notes: page.notes.clone(),
        };
        let made =
            tegas_render::append_signature_page(base, &sheet, &theme, &stamp(page.source.clone()))
                .map_err(|e| e.to_string())?;
        match attach {
            None => Ok(made),
            Some(sealed) => embed(made, sealed).map_err(|e| e.to_string()),
        }
    }
}

/// Attaches the sealed file, uncompressed, as one more incremental update.
fn embed(pdf: Vec<u8>, sealed: &[u8]) -> Result<Vec<u8>, lopdf::Error> {
    use lopdf::{
        dictionary, Dictionary, Document, IncrementalDocument, LoadOptions, Object, Stream,
    };
    let limit = LoadOptions::with_max_decompressed_size(tegas_render::MAX_PDF_STREAM);
    let previous = Document::load_mem_with_options(&pdf, limit)?;
    let root = previous.trailer.get(b"Root")?.as_reference()?;
    let mut names: Dictionary = match previous.catalog()?.get(b"Names") {
        Ok(Object::Reference(id)) => previous.get_dictionary(*id)?.clone(),
        Ok(object) => object.as_dict()?.clone(),
        Err(_) => Dictionary::new(),
    };
    let max_id = previous.max_id;
    let mut update = IncrementalDocument::create_from(pdf, previous);
    update.opt_clone_object_to_new_document(root)?;
    let new = &mut update.new_document;
    new.max_id = max_id;
    let file = new.add_object(
        Stream::new(
            dictionary! { "Type" => "EmbeddedFile", "Subtype" => "application/zip" },
            sealed.to_vec(),
        )
        .with_compression(false),
    );
    let name = || Object::string_literal("sealed.tegasx");
    let spec = new.add_object(dictionary! {
        "Type" => "Filespec",
        "F" => name(),
        "UF" => name(),
        "EF" => dictionary! { "F" => file, "UF" => file },
        "AFRelationship" => "Source",
    });
    names.set(
        "EmbeddedFiles",
        dictionary! { "Names" => vec![name(), Object::Reference(spec)] },
    );
    let catalog = new.get_object_mut(root)?.as_dict_mut()?;
    catalog.set("Names", names);
    catalog.set("AF", vec![Object::Reference(spec)]);
    let mut out = Vec::new();
    update.save_to(&mut out)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use tegas_seal::Renderer;

    /// `seal` and `verify` make the PDF through this renderer, so it must put
    /// the page code on the pages as `export pdf` does.
    #[test]
    fn a_sealed_pdf_has_the_page_code() {
        let sample = include_str!("../../../conformance/samples/minutes-weekly-en.tegas");
        let source = sample.replacen("lang: en\n", "lang: en\npage-code: yes\n", 1);
        let source = source.as_bytes();
        let id = tegas_theme::DEFAULT_THEME;
        let theme = tegas_theme::builtin_theme(id).unwrap();
        let attachments = Default::default();
        let input = tegas_seal::RenderInput {
            source,
            profile_id: "minutes@1.0",
            profile: &tegas_core::builtin_profile("minutes@1.0").unwrap(),
            theme_id: id,
            theme,
            attachments: &attachments,
        };
        let made = super::Engine.render(&input).unwrap();
        let shown = lopdf::Document::load_mem(&made)
            .unwrap()
            .extract_text(&[1])
            .unwrap();
        let report = tegas_core::check(
            source,
            &tegas_core::Options {
                profiles: &tegas_core::builtin_profile,
                attachments: &[],
                baseline: None,
            },
        );
        let stamp = super::page_stamp(
            source,
            &report,
            &tegas_core::builtin_profile,
            id,
            theme,
            &attachments,
        );
        let code = tegas_core::page_code::printed(&stamp.page_code.unwrap());
        assert!(shown.contains(&code), "{shown}");
    }

    #[test]
    fn earlier_engine_versions_stay_released() {
        let released = super::Engine.released();
        assert!(released.contains(&"0.1.1"), "{released:?}");
        assert_eq!(released.last(), Some(&super::VERSION));
        assert!(released.contains(&"0.2.0"), "{released:?}");
        assert_eq!(super::Engine.same_bytes(), ["0.2.0", "0.3.0"]);
    }

    /// A reader of the spec must know the same releases as this program, or a
    /// genuine file looks made up (SEAL section 12.1, S3008).
    #[test]
    fn the_spec_lists_the_released_engines() {
        let list: Vec<String> = super::Engine
            .released()
            .iter()
            .map(|v| format!("`{v}`"))
            .collect();
        let line = format!("The released engine versions are: {}.", list.join(", "));
        let spec = include_str!("../../../spec/SEAL.md");
        assert!(spec.lines().any(|l| l.trim() == line), "SEAL.md: {line}");
    }

    #[test]
    fn the_engine_version_is_pinned_to_the_render_crate() {
        let made = tegas_render::engine_version();
        assert!(
            made.starts_with("tegas-render; typst 0.15.1; lopdf 0.48.0; layout 10 "),
            "the render crate changed ({made}): add a version to engine::RELEASED"
        );
    }
}
