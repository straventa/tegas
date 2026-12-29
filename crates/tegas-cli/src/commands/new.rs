use std::path::PathBuf;

use clap::ValueEnum;
use tegas_core::Options;

use crate::context::{self, Global, Outcome};
use crate::state;

macro_rules! samples {
    ($($file:literal),+ $(,)?) => {
        &[$(include_str!(concat!("../../../../conformance/samples/", $file))),+]
    };
}

/// For each released profile and language, the first sample that
/// `samples.json` lists. A test holds the list to that.
const STARTERS: &[&str] = samples![
    "uat-payment-page-en.tegas",
    "uat-absensi-id.tegas",
    "deliverable-website-en.tegas",
    "deliverable-pelatihan-id.tegas",
    "contract-software-en.tegas",
    "contract-pengadaan-id.tegas",
    "sprint-shop-en.tegas",
    "sprint-gudang-id.tegas",
    "user-guide-invoice-en.tegas",
    "panduan-kasir-id.tegas",
    "minutes-weekly-en.tegas",
    "notulen-rapat-id.tegas",
    "record-queue-en.tegas",
    "keputusan-penyimpanan-id.tegas",
    "api-orders-en.tegas",
    "config-web-kubernetes-en.tegas",
    "config-aplikasi-id.tegas",
    "quotation-booking-en.tegas",
    "quotation-booking-id.tegas",
    "invoice-network-en.tegas",
    "invoice-kasir-id.tegas",
    "purchase-order-laptops-en.tegas",
    "purchase-order-laptops-id.tegas",
    "change-request-booking-en.tegas",
    "change-request-booking-id.tegas",
    "statement-of-work-booking-en.tegas",
    "statement-of-work-booking-id.tegas",
    "handover-laptops-en.tegas",
    "handover-laptops-id.tegas",
    "payment-receipt-en.tegas",
    "payment-receipt-id.tegas",
    "expense-claim-perjalanan-id.tegas",
    "incident-review-checkout-en.tegas",
    "uat-booking-en.tegas",
    "uat-gudang-id.tegas",
    "handover-signed-en.tegas",
    "handover-signed-id.tegas",
    "acceptance-booking-en.tegas",
    "berita-acara-penerimaan-id.tegas",
];

#[derive(Clone, Copy, PartialEq, ValueEnum)]
pub enum Lang {
    En,
    Id,
}

#[derive(clap::Args)]
pub struct Args {
    /// The type: `invoice`, or with its version `invoice@1.0`
    #[arg(value_name = "TYPE")]
    kind: String,
    /// The language of the document [default: en, or the only one there is]
    #[arg(long, value_enum)]
    lang: Option<Lang>,
    /// The file to write. A file that is there is never replaced
    /// [default: standard output]
    #[arg(short, long, value_name = "FILE")]
    output: Option<PathBuf>,
}

/// The value of a front matter key of a sample.
fn front<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.lines()
        .skip(1)
        .take_while(|line| *line != "---")
        .find_map(|line| line.strip_prefix(key)?.strip_prefix(": "))
}

fn starter(id: &str, lang: Option<Lang>) -> Result<&'static str, String> {
    let of = |lang: &str| {
        STARTERS
            .iter()
            .find(|t| front(t, "profile") == Some(id) && front(t, "lang") == Some(lang))
            .copied()
    };
    let (en, indonesian) = (of("en"), of("id"));
    let (wanted, code, other) = match lang {
        None => (en.or(indonesian), "en", "id"),
        Some(Lang::En) => (en, "en", "id"),
        Some(Lang::Id) => (indonesian, "id", "en"),
    };
    wanted.ok_or_else(|| match en.or(indonesian) {
        Some(_) => format!(
            "there is no `{code}` starter for {id}, only `{other}`. Use --lang {other}, or leave --lang out"
        ),
        None => format!("there is no starter for {id}"),
    })
}

pub fn run(args: &Args, global: &Global) -> Result<Outcome, String> {
    let id = super::profiles::find(&args.kind, global.profile_dir.as_deref())?;
    let text = starter(&id, args.lang)?;
    match &args.output {
        Some(path) => {
            if std::fs::symlink_metadata(path).is_ok() {
                return Err(format!(
                    "{} is already there. Give another name",
                    path.display()
                ));
            }
            state::write(path, text.as_bytes(), false)?;
        }
        None => context::print(text)?,
    }
    // Some samples name pictures and logs, which are not part of the program.
    let folder = args
        .output
        .as_deref()
        .map_or_else(|| PathBuf::from("."), |p| super::export::folder(p, None));
    let options = Options {
        profiles: &tegas_core::builtin_profile,
        attachments: &[],
        baseline: None,
    };
    let missing: Vec<String> = tegas_core::check(text.as_bytes(), &options)
        .document
        .map(|d| d.referenced_files())
        .unwrap_or_default()
        .into_iter()
        .filter(|name| !super::check::exists(&folder, name))
        .collect();
    if !missing.is_empty() {
        eprintln!(
            "This document names files that are not there yet: {}.\n`tegas check` reports errors until they are. Put your own files with these names in the folder of the document, or change the names in the document.",
            missing.join(", ")
        );
    }
    Ok(Outcome::Right)
}
