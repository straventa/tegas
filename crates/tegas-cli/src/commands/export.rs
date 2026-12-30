use std::path::{Path, PathBuf};

use clap::ValueEnum;
use tegas_core::{Options, Report};
use tegas_data::{Loss, Request, Target};
use tegas_render::{Attachments, RenderError};
use tegas_theme::Theme;

use crate::context::{self, Global, Outcome};
use crate::{engine, state};

/// The largest attached file, and all of them together.
const MAX_ATTACHMENTS: usize = 104_857_600;

#[derive(Clone, Copy, PartialEq, ValueEnum)]
pub enum To {
    Html,
    Pdf,
    Docx,
    Xlsx,
    /// GitHub Flavored Markdown
    Md,
    /// A .tex file for LuaLaTeX or XeLaTeX. Its PDF is not the signed PDF
    Latex,
    /// One table
    Csv,
    Json,
    Yaml,
    Toml,
    Env,
    Properties,
    #[value(name = "k8s", alias = "kubernetes")]
    Kubernetes,
    Compose,
    JsonSchema,
    #[value(name = "openapi")]
    OpenApi,
    #[value(name = "openapi-yaml")]
    OpenApiYaml,
    Proto,
}

#[derive(clap::Args)]
pub struct Args {
    /// What to write
    #[arg(value_enum)]
    to: To,
    /// The document
    file: PathBuf,
    /// The file to write [default: standard output, for text formats]
    #[arg(short, long, value_name = "FILE")]
    output: Option<PathBuf>,
    /// Replace the output file if it is there
    #[arg(long)]
    force: bool,
    /// The folder of the attached files [default: the folder of the document]
    #[arg(long, value_name = "DIR")]
    attachments: Option<PathBuf>,
    /// An older version, to stop changes that break old programs
    #[arg(long, value_name = "FILE")]
    baseline: Option<PathBuf>,
    /// The key of a `{data}` section to take, or for csv of the section with
    /// the table
    #[arg(long, value_name = "KEY")]
    section: Vec<String>,
    /// The record, for json-schema
    #[arg(long, value_name = "NAME")]
    record: Option<String>,
    /// Allow a loss: big-numbers, services, operations, nullable,
    /// formula-cells, long-numbers or tables-only
    #[arg(long, value_name = "LOSS")]
    allow: Vec<String>,
    /// xlsx: write the tables and leave out everything else
    #[arg(long)]
    tables_only: bool,
    /// docx and xlsx: put the whole source inside the file
    #[arg(long)]
    embed_source: bool,
}

/// The folder that the attached files are read from.
pub fn folder(document: &Path, given: Option<&Path>) -> PathBuf {
    given.map(Path::to_path_buf).unwrap_or_else(|| {
        match document.parent().filter(|p| !p.as_os_str().is_empty()) {
            Some(parent) => parent.to_path_buf(),
            None => PathBuf::from("."),
        }
    })
}

/// The document with the files that it names, and those files.
pub fn load(
    global: &Global,
    path: &Path,
    attachments: Option<&Path>,
    baseline: Option<&[u8]>,
) -> Result<(Vec<u8>, Report, Attachments), String> {
    let source = context::read_file(path)?;
    let profiles = |id: &str| global.profile(id);
    let mut options = Options {
        profiles: &profiles,
        attachments: &[],
        baseline,
    };
    let base = folder(path, attachments);
    let first = tegas_core::check(&source, &options);
    let named = first
        .document
        .as_ref()
        .map(|d| d.referenced_files())
        .unwrap_or_default();
    let mut files = Attachments::new();
    let mut total = 0;
    for name in named {
        if super::check::exists(&base, &name) {
            let bytes = context::read_limited(&base.join(&name), MAX_ATTACHMENTS - total)?;
            total += bytes.len();
            if total > MAX_ATTACHMENTS {
                return Err("the attached files are too large".into());
            }
            files.insert(name, bytes);
        }
    }
    let found: Vec<String> = files.keys().cloned().collect();
    options.attachments = &found;
    let report = tegas_core::check(&source, &options);
    Ok((source, report, files))
}

/// The theme of the document, with its name and the bytes of its file.
fn theme(global: &Global, report: &Report) -> Result<(Theme, String, Vec<u8>), String> {
    let id = report
        .document
        .as_ref()
        .and_then(|d| d.front_value("theme"))
        .unwrap_or(tegas_theme::DEFAULT_THEME);
    let bytes = global
        .theme(id)
        .ok_or_else(|| format!("the theme `{id}` was not found"))?;
    let theme = Theme::parse(id, &bytes).map_err(|e| e.to_string())?;
    Ok((theme, id.to_string(), bytes))
}

/// The stamp of a PDF, with the page code if the document asks for one.
fn stamp(
    global: &Global,
    source: &[u8],
    report: &Report,
    (theme_id, theme): (&str, &[u8]),
    files: &Attachments,
) -> tegas_render::Stamp {
    let profiles = |id: &str| global.profile(id);
    engine::page_stamp(source, report, &profiles, theme_id, theme, files)
}

/// Prints a line for each character that the fonts of a PDF or LaTeX file do
/// not have, with its place, and gives what else there is to say.
fn why_not_made(file: &Path, source: &[u8], error: &RenderError) -> String {
    let Some(problems) = tegas_render::character_problems(source, error) else {
        return error.to_string();
    };
    for (at, what) in problems {
        let place = at.map_or(String::new(), |p| format!(":{}:{}", p.line, p.column));
        eprintln!("{}{place}: {what}", file.display());
    }
    match error {
        RenderError::LatexGlyph(_) => "no LaTeX file was made".into(),
        _ => "no PDF was made".into(),
    }
}

/// Says where the characters are that stopped the PDF of a sealed file. The
/// sealing library only passes on a text, so the PDF is tried once more.
pub fn why_not_sealed(file: &Path, attachments: Option<&Path>, global: &Global) -> Option<String> {
    let (source, report, files) = load(global, file, attachments, None).ok()?;
    let (theme, id, bytes) = theme(global, &report).ok()?;
    let stamp = stamp(global, &source, &report, (&id, &bytes), &files);
    let error = tegas_render::render_pdf(&report, &theme, &files, &stamp).err()?;
    matches!(error, RenderError::NoGlyph(_)).then(|| why_not_made(file, &source, &error))
}

/// Writes the pictures of a LaTeX file into its folder. None is written when
/// one of them may not be.
fn write_beside(
    output: Option<&Path>,
    files: &[(String, Vec<u8>)],
    force: bool,
) -> Result<(), String> {
    if files.is_empty() {
        return Ok(());
    }
    let output = output.ok_or("the document has pictures. Name the output with -o FILE")?;
    let folder = folder(output, None);
    // A picture that is there with the same bytes is left as it is.
    let mut new = Vec::new();
    for (name, bytes) in files {
        let path = folder.join(name);
        if context::read_limited(&path, bytes.len()).is_ok_and(|there| there == *bytes) {
            continue;
        }
        state::may_write(&path, force)?;
        new.push((path, bytes));
    }
    for (path, bytes) in new {
        state::write(&path, bytes, force)?;
    }
    Ok(())
}

pub fn run(args: &Args, global: &Global) -> Result<Outcome, String> {
    if let Some(path) = &args.output {
        state::may_write(path, args.force)?;
    }
    if args.output.is_none() && matches!(args.to, To::Pdf | To::Docx | To::Xlsx) {
        return Err("this is not a text file. Name the output with -o FILE".into());
    }
    let mut losses = Vec::new();
    let (mut long_numbers, mut tables_only) = (false, args.tables_only);
    for name in &args.allow {
        match name.as_str() {
            "long-numbers" => long_numbers = true,
            "tables-only" => tables_only = true,
            _ => losses.push(
                Loss::from_name(name).ok_or_else(|| format!("`{name}` is not a loss to allow"))?,
            ),
        }
    }
    let baseline = args
        .baseline
        .as_deref()
        .map(context::read_file)
        .transpose()?;
    let (source, report, files) = load(
        global,
        &args.file,
        args.attachments.as_deref(),
        baseline.as_deref(),
    )?;
    if report.has_errors() {
        eprint!("{}", context::lines(&args.file, &report.diagnostics));
        return Ok(Outcome::Wrong);
    }
    let bytes: Vec<u8> = match args.to {
        To::Html => tegas_render::render_html(&report, &theme(global, &report)?.0, &files)
            .map_err(|e| e.to_string())?
            .into_bytes(),
        To::Pdf => {
            let (theme, id, bytes) = theme(global, &report)?;
            let stamp = stamp(global, &source, &report, (&id, &bytes), &files);
            tegas_render::render_pdf(&report, &theme, &files, &stamp)
                .map_err(|e| why_not_made(&args.file, &source, &e))?
        }
        To::Docx | To::Xlsx => {
            let profiles = |id: &str| global.profile(id);
            let themes = |id: &str| global.theme(id);
            let files: Vec<(String, Vec<u8>)> = files.into_iter().collect();
            let options = tegas_office::ExportOptions {
                profiles: &profiles,
                themes: &themes,
                files: &files,
                embed_source: args.embed_source,
                allow_long_numbers: long_numbers,
                tables_only,
            };
            let made = if args.to == To::Docx {
                tegas_office::export_docx(&source, &options)
            } else {
                tegas_office::export_xlsx(&source, &options)
            };
            // The library does not know the name of the option here.
            made.map_err(|e| {
                e.to_string().replace(
                    "Ask for tables only,",
                    "Ask for tables only with --tables-only,",
                )
            })?
        }
        To::Md => tegas_render::render_markdown(&report, &theme(global, &report)?.0)
            .map_err(|e| e.to_string())?
            .into_bytes(),
        To::Latex => {
            let made = tegas_render::render_latex(&report, &theme(global, &report)?.0, &files)
                .map_err(|e| why_not_made(&args.file, &source, &e))?;
            write_beside(args.output.as_deref(), &made.files, args.force)?;
            for warning in &made.warnings {
                eprintln!("warning: {warning}");
            }
            made.tex.into_bytes()
        }
        _ => {
            let target = match args.to {
                To::Csv => Target::Csv,
                To::Json => Target::Json,
                To::Yaml => Target::Yaml,
                To::Toml => Target::Toml,
                To::Env => Target::Env,
                To::Properties => Target::Properties,
                To::Kubernetes => Target::Kubernetes,
                To::Compose => Target::Compose,
                To::JsonSchema => Target::JsonSchema,
                To::OpenApi => Target::OpenApiJson,
                To::OpenApiYaml => Target::OpenApiYaml,
                _ => Target::Proto,
            };
            let sections: Vec<&str> = args.section.iter().map(String::as_str).collect();
            let request = Request {
                target,
                sections: &sections,
                record: args.record.as_deref(),
                allow: &losses,
            };
            tegas_data::export(&report, &request)
                .map_err(|e| e.to_string())?
                .into_bytes()
        }
    };
    match &args.output {
        Some(path) => state::write(path, &bytes, args.force)?,
        None => context::print(&String::from_utf8_lossy(&bytes))?,
    }
    Ok(Outcome::Right)
}
