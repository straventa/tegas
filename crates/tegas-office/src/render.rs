//! A checked document with its theme, and the text that both targets show.

use tegas_core::ast::{self, Block, BlockKind, Cell, CellContent, Column, Document};
use tegas_core::profile::{contents_depth, field_label, wants_page_code, Profile};
use tegas_core::value::TypeName;
use tegas_theme::Theme;

use crate::{ExportOptions, OfficeError};

/// A no-break space keeps a shown value on one line.
pub(crate) const NBSP: char = '\u{A0}';

pub(crate) struct Loaded<'a> {
    pub document: Document,
    pub profile: Option<Profile>,
    pub theme: Theme,
    pub files: &'a [(String, Vec<u8>)],
}

pub(crate) fn theme_of(
    document: &Document,
    themes: &dyn Fn(&str) -> Option<Vec<u8>>,
) -> Result<Theme, OfficeError> {
    let id = document
        .front_value("theme")
        .unwrap_or(tegas_theme::DEFAULT_THEME);
    let bytes = themes(id).ok_or_else(|| {
        OfficeError::new(format!("The theme `{id}` is not known. Use a known theme"))
    })?;
    Theme::parse(id, &bytes)
        .map_err(|why| OfficeError::new(format!("The theme `{id}` is wrong: {why}")))
}

/// Checks the source. Only a document without errors is exported.
pub(crate) fn load<'a>(
    source: &[u8],
    options: &ExportOptions<'a>,
) -> Result<Loaded<'a>, OfficeError> {
    let names: Vec<String> = options.files.iter().map(|f| f.0.clone()).collect();
    let report = tegas_core::check(
        source,
        &tegas_core::Options {
            profiles: options.profiles,
            attachments: &names,
            baseline: None,
        },
    );
    if report.has_errors() {
        return Err(OfficeError {
            message: "The document has errors. Run the check, fix them and export again".into(),
            diagnostics: report.diagnostics,
        });
    }
    let document = report
        .document
        .ok_or_else(|| OfficeError::new("The document could not be read"))?;
    let theme = theme_of(&document, options.themes)?;
    Ok(Loaded {
        document,
        profile: report.profile,
        theme,
        files: options.files,
    })
}

impl Loaded<'_> {
    pub fn lang(&self) -> Option<&str> {
        self.document.front_value("lang")
    }

    pub fn title(&self) -> &str {
        self.document.front_value("title").unwrap_or("")
    }

    /// The language of the words and labels that are shown.
    pub fn shown_lang(&self) -> &str {
        self.lang().unwrap_or_else(|| self.theme.default_locale())
    }

    /// The word of the profile for a value of one of its lists.
    pub fn word(&self, ty: TypeName, list: Option<&str>, raw: &str) -> Option<String> {
        let profile = self.profile.as_ref()?;
        (ty == TypeName::Enum)
            .then(|| profile.shown_value(list?, raw, self.shown_lang()))
            .flatten()
    }

    /// The deepest heading level of the contents list, if there is one.
    pub fn contents(&self) -> Option<usize> {
        contents_depth(&self.document, self.profile.as_ref())
    }

    /// The line that says which profile was used, after the fields.
    pub fn profile_line(&self) -> Option<(String, String)> {
        self.profile.as_ref()?.line(self.shown_lang())
    }

    /// The text to print for a value.
    pub fn show(&self, ty: TypeName, raw: &str) -> Result<String, OfficeError> {
        use TypeName::*;
        let shown = self
            .theme
            .locale(self.lang())
            .display(ty, raw)
            .map_err(|e| OfficeError::new(e.to_string()))?;
        Ok(match ty {
            Money | Quantity | Size | Date | Span => shown.replace(' ', &NBSP.to_string()),
            Period => shown
                .split(" \u{2013} ")
                .map(|d| d.replace(' ', &NBSP.to_string()))
                .collect::<Vec<_>>()
                .join(" \u{2013} "),
            _ => shown,
        })
    }

    /// Front matter shown under the title: every key that does not belong to
    /// the format itself.
    pub fn fields(&self) -> Result<Vec<(String, String)>, OfficeError> {
        let mut out = Vec::new();
        for field in &self.document.front {
            if matches!(
                field.key.as_str(),
                "format" | "profile" | "title" | "lang" | "theme"
            ) || (field.key == "contents" && self.contents().is_some())
                // Only a PDF prints the page code (TARGETS).
                || (field.key == "page-code"
                    && wants_page_code(&self.document, self.profile.as_ref()))
            {
                continue;
            }
            let declared = self.profile.as_ref().and_then(|p| p.fields.get(&field.key));
            let ty = declared.and_then(|(name, list)| Some((TypeName::from_name(name)?, list)));
            let text = match ty {
                Some((ty, list)) => self
                    .word(ty, list.as_deref(), &field.raw)
                    .or_else(|| self.show(ty, &field.raw).ok())
                    .unwrap_or_else(|| field.raw.clone()),
                None => field.raw.clone(),
            };
            let label = field_label(self.profile.as_ref(), &field.key, self.shown_lang());
            out.push((label, text));
        }
        Ok(out)
    }

    /// The text of a cell of a typed column, or of a marker.
    pub fn cell_text(
        &self,
        cell: &Cell,
        column: &Column,
        verbatim: bool,
    ) -> Result<String, OfficeError> {
        let ty = column.ty.as_ref().and_then(ast::TypeSpec::known);
        let list = column.ty.as_ref().and_then(|t| t.argument.as_deref());
        let one = |raw: &str| match ty {
            Some(ty) if !verbatim => match self.word(ty, list, raw) {
                Some(word) => Ok(word),
                None => self.show(ty, raw),
            },
            _ => Ok(raw.to_string()),
        };
        Ok(match &cell.content {
            CellContent::Blank => String::new(),
            CellContent::Rich(content) => ast::plain_text(content),
            CellContent::Value { raw, .. } => one(raw)?,
            CellContent::List(items) => items
                .iter()
                .map(|i| one(&i.raw))
                .collect::<Result<Vec<_>, _>>()?
                .join(", "),
            CellContent::Marker { label } => label.clone(),
        })
    }
}

/// Walks the blocks and says for each whether it is in a tagged section, where
/// values are printed as written.
#[derive(Default)]
pub(crate) struct Sections {
    stack: Vec<(usize, bool)>,
}

impl Sections {
    pub fn verbatim(&mut self, block: &Block) -> bool {
        if let BlockKind::Heading(h) = &block.kind {
            while self.stack.last().is_some_and(|s| s.0 >= h.level) {
                self.stack.pop();
            }
            let inside = self.stack.last().is_some_and(|s| s.1);
            self.stack.push((h.level, inside || h.tag.is_some()));
        }
        self.stack.last().is_some_and(|s| s.1)
    }
}
