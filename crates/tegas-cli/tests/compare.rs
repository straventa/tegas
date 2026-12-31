//! `tegas compare` through the command: a sealed made-up contract is
//! "printed", "scanned" with the generator of `tegas-paper`, and compared.

mod common;
#[path = "../../tegas-paper/tests/gen/mod.rs"]
mod paper;

use std::path::{Path, PathBuf};
use std::process::Output;
use std::sync::OnceLock;

use common::{command, folder, home, text, Provider};
use paper::{Capture, Pen, Rng, Sheet};

const THEME: &str = "straventa@1.0";
const NOTE: &str = "This compares pictures. It does not say that the paper or the signatures are genuine. A person decides.";

struct Paper {
    dir: PathBuf,
    home: PathBuf,
    sealed: PathBuf,
    final_pdf: PathBuf,
    /// The PDF inside the sealed file, and each of its pages scanned clean.
    pdf: Vec<u8>,
    scans: Vec<PathBuf>,
}

fn s(path: &Path) -> &str {
    path.to_str().unwrap()
}

fn done(out: Output) {
    assert!(
        out.status.success(),
        "{}\n{}",
        text(&out.stdout),
        text(&out.stderr)
    );
}

fn jpeg(path: &Path, sheet: &Sheet, seed: u64) -> PathBuf {
    let scan = paper::capture(sheet, 600, Capture::Scan, 0, &mut Rng::new(seed));
    std::fs::write(path, scan).unwrap();
    path.to_path_buf()
}

/// Seals `source`, signs it and makes the final PDF.
fn seal(name: &str, source: &str) -> Paper {
    let dir = folder(name);
    let provider = Provider::start(&folder(&format!("{name}-provider")));
    let home = home(&dir, &provider);
    let note = dir.join("contract.tegas");
    std::fs::write(&note, source).unwrap();
    let sealed = dir.join("sealed.tegasx");
    let author = "Hana <hana@vendor.example>";
    let signer = "Budi <budi@client.example>";
    let seal = [
        "seal",
        s(&note),
        "--author",
        author,
        "--signer",
        signer,
        "-o",
        s(&sealed),
    ];
    done(provider.login(&home, &seal, "hana@vendor.example"));
    let signed = dir.join("signed.tegasx");
    let sign = [
        "sign",
        s(&sealed),
        "--as",
        "budi@client.example",
        "-o",
        s(&signed),
    ];
    done(provider.login(&home, &sign, "budi@client.example"));
    let final_pdf = dir.join("final.pdf");
    let finalize = ["finalize", s(&signed), "-o", s(&final_pdf)];
    done(command(&home).args(finalize).output().unwrap());
    let bytes = std::fs::read(&signed).unwrap();
    let pdf = tegas_seal::Container::open(&bytes).unwrap().pdf().to_vec();
    let scans = (0..paper::page_count(&pdf))
        .map(|i| {
            let path = dir.join(format!("scan-{}.jpg", i + 1));
            jpeg(&path, &paper::print(&pdf, i, 600), 30 + i as u64)
        })
        .collect();
    Paper {
        dir,
        home,
        sealed: signed,
        final_pdf,
        pdf,
        scans,
    }
}

fn source() -> String {
    paper::source("contract-pengadaan-id")
}

/// The sealed contract with a code on every page.
fn coded() -> &'static Paper {
    static PAPER: OnceLock<Paper> = OnceLock::new();
    PAPER.get_or_init(|| {
        let source = source().replacen("\n---\n", "\npage-code: yes\n---\n", 1);
        let paper = seal("compare", &source);
        assert!(paper.scans.len() > 1, "the sample has one page");
        paper
    })
}

/// Runs `compare` and gives its exit code and what it printed.
fn compare(paper: &Paper, scans: &[&Path], with: &Path, more: &[&str]) -> (i32, String) {
    let out = command(&paper.home)
        .arg("compare")
        .args(scans)
        .args(["--with", s(with)])
        .args(more)
        .output()
        .unwrap();
    let all = text(&out.stdout) + &text(&out.stderr);
    (out.status.code().unwrap(), all)
}

/// The clean scans, with `first` in place of that of page 1.
fn with_first<'a>(paper: &'a Paper, first: &'a Path) -> Vec<&'a Path> {
    std::iter::once(first)
        .chain(paper.scans[1..].iter().map(PathBuf::as_path))
        .collect()
}

fn clean(paper: &Paper) -> Vec<&Path> {
    paper.scans.iter().map(PathBuf::as_path).collect()
}

#[test]
fn clean_pages_are_compared_and_written() {
    let paper = coded();
    let out = paper.dir.join("out");
    let (code, shown) = compare(paper, &clean(paper), &paper.sealed, &["-o", s(&out)]);
    assert_eq!(code, 0, "{shown}");
    assert!(shown.starts_with("Paper comparison: preview\n"), "{shown}");
    assert!(shown.contains("made again from its source"), "{shown}");
    assert!(shown.contains("1 of 1 signers signed"), "{shown}");
    assert!(shown.contains("page 1/"), "{shown}");
    assert!(shown.ends_with(&format!("{NOTE}\n")), "{shown}");
    assert!(
        shown.contains("the outer 5 mm of the sheet: not checked"),
        "{shown}"
    );
    assert!(!shown.contains("identity not checked"), "{shown}");
    assert!(std::fs::read(out.join("page-2.png"))
        .unwrap()
        .starts_with(b"\x89PNG"));
    let report = std::fs::read_to_string(out.join("report.json")).unwrap();
    assert!(report.contains("\"status\": \"preview\""), "{report}");
    assert!(report.contains("\"picture\": \"page-1.png\""), "{report}");
    assert!(report.contains("\"identity-checked\": true"), "{report}");
    assert!(report.contains("\"edge-mm\": 5"), "{report}");
    // Nothing is replaced without --force.
    let (code, shown) = compare(paper, &clean(paper), &paper.sealed, &["-o", s(&out)]);
    assert!(code == 2 && shown.contains("--force"), "{code} {shown}");
    let again = ["-o", s(&out), "--force", "--json"];
    let (code, shown) = compare(paper, &clean(paper), &paper.sealed, &again);
    assert_eq!(code, 0, "{shown}");
    assert!(
        shown.contains("\"exit-code\": 0") && shown.contains(NOTE),
        "{shown}"
    );
}

#[test]
fn a_changed_digit_and_another_document_are_wrong() {
    let paper = coded();
    let original = paper::export(&source(), THEME).unwrap();
    let edited = source().replacen("Jalan Contoh 2, Sidoarjo", "Jalan Contoh 7, Sidoarjo", 1);
    let forged = paper::forge(&edited, THEME, &original).unwrap();
    let scan = jpeg(
        &paper.dir.join("forged.jpg"),
        &paper::print(&forged, 0, 600),
        5,
    );
    let (code, shown) = compare(paper, &with_first(paper, &scan), &paper.sealed, &[]);
    assert!(
        code == 1 && shown.contains("print differs"),
        "{code} {shown}"
    );

    let other = paper::export(&source().replacen("221/PKS", "222/PKS", 1), THEME).unwrap();
    let scan = jpeg(
        &paper.dir.join("other.jpg"),
        &paper::print(&other.pdf, 0, 600),
        7,
    );
    let (code, shown) = compare(paper, &with_first(paper, &scan), &paper.sealed, &[]);
    assert_eq!(code, 1, "{shown}");
    assert!(shown.contains("another document"), "{shown}");
    assert!(shown.contains("Missing pages: 1\n"), "{shown}");
}

#[test]
fn pen_and_a_missing_page_need_a_person() {
    let paper = coded();
    let mut sheet = paper::print(&paper.pdf, 0, 600);
    let mut rng = Rng::new(11);
    paper::pen(&mut sheet, 600, Pen::Blank, true, &mut rng).unwrap();
    let scan = jpeg(&paper.dir.join("pen.jpg"), &sheet, 11);
    let (code, shown) = compare(paper, &with_first(paper, &scan), &paper.sealed, &[]);
    assert!(code == 3 && shown.contains("added ink"), "{code} {shown}");

    let (code, shown) = compare(paper, &clean(paper)[..1], &paper.sealed, &[]);
    assert_eq!(code, 3, "{shown}");
    assert!(shown.contains("Missing pages: 2"), "{shown}");

    let mut twice = clean(paper);
    twice.push(&paper.scans[0]);
    let out = paper.dir.join("twice");
    let (code, shown) = compare(paper, &twice, &paper.sealed, &["-o", s(&out)]);
    assert!(code == 3 && shown.contains(": twice"), "{code} {shown}");
    assert!(out.join("page-1-2.png").is_file());
}

#[test]
fn a_page_without_a_qr_needs_its_number() {
    let paper = coded();
    let mut sheet = paper::print(&paper.pdf, 0, 600);
    let start = (sheet.h - (31.0 * 600.0 / 25.4) as usize) * sheet.w * 3;
    sheet.px[start..].fill(255);
    let scan = jpeg(&paper.dir.join("bare.jpg"), &sheet, 9);
    let scans = with_first(paper, &scan);
    let (code, shown) = compare(paper, &scans, &paper.sealed, &[]);
    assert!(code == 3 && shown.contains("--page N"), "{code} {shown}");
    let (_, shown) = compare(paper, &scans, &paper.sealed, &["--page", "1"]);
    // The foot of the page was cut off, so it is found, with boxes there.
    assert!(
        shown.contains("page 1/") && !shown.contains("Missing"),
        "{shown}"
    );
}

/// A PDF with one scanned picture on each A4 page, as a scanner writes it.
fn scan_pdf(path: &Path, pictures: &[&Path]) {
    use lopdf::{dictionary, Document, Object, Stream};
    let mut doc = Document::with_version("1.7");
    let pages = doc.new_object_id();
    let mut kids: Vec<Object> = Vec::new();
    for picture in pictures {
        let bytes = std::fs::read(picture).unwrap();
        let size = image::load_from_memory(&bytes).unwrap();
        let picture = doc.add_object(Stream::new(
            dictionary! {
                "Type" => "XObject", "Subtype" => "Image",
                "Width" => size.width() as i64, "Height" => size.height() as i64,
                "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8,
                "Filter" => "DCTDecode",
            },
            bytes,
        ));
        let content = doc.add_object(Stream::new(
            dictionary! {},
            b"q 595.28 0 0 841.89 0 0 cm /P Do Q".to_vec(),
        ));
        let page = doc.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages, "Contents" => content,
            "MediaBox" => vec![0.into(), 0.into(), 595.28.into(), 841.89.into()],
            "Resources" => dictionary! { "XObject" => dictionary! { "P" => picture } },
        });
        kids.push(page.into());
    }
    let count = kids.len() as i64;
    let tree = dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => count };
    doc.objects.insert(pages, tree.into());
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    doc.trailer.set("Root", catalog);
    doc.save(path).unwrap();
}

#[test]
fn a_scan_pdf_with_several_pages() {
    let paper = coded();
    let path = paper.dir.join("scan.pdf");
    let mut backwards = clean(paper);
    backwards.reverse();
    scan_pdf(&path, &backwards);
    let (code, shown) = compare(paper, &[&path], &paper.sealed, &[]);
    assert_eq!(code, 0, "{shown}");
    assert!(shown.contains("page 2 of it"), "{shown}");
}

#[test]
fn an_export_and_a_final_pdf_work_as_the_original() {
    let paper = coded();
    let export = paper.dir.join("export.pdf");
    let note = paper.dir.join("contract.tegas");
    let args = ["export", "pdf", s(&note), "-o", s(&export)];
    done(command(&paper.home).args(args).output().unwrap());
    let (code, shown) = compare(paper, &clean(paper), &export, &[]);
    assert!(
        code == 0 && shown.contains("Nothing vouches"),
        "{code} {shown}"
    );
    let (code, shown) = compare(paper, &clean(paper), &paper.final_pdf, &[]);
    assert_eq!(code, 0, "{shown}");
    let last = paper.scans.len() + 1;
    let said = format!(
        "Page {last} of the PDF has no page code, such as a signature page. It was not compared."
    );
    assert!(shown.contains(&said), "{shown}");
}

#[test]
fn a_document_without_page_code_goes_by_number_or_order() {
    let paper = seal("compare-plain", &source());
    let (code, shown) = compare(&paper, &clean(&paper), &paper.sealed, &[]);
    assert_eq!(code, 0, "{shown}");
    assert!(shown.contains("identity not checked"), "{shown}");
    let one = &clean(&paper)[..1];
    let (code, shown) = compare(&paper, one, &paper.sealed, &[]);
    assert!(code == 3 && shown.contains("--page N"), "{code} {shown}");
    let (code, shown) = compare(&paper, one, &paper.sealed, &["--page", "1"]);
    assert!(code == 3 && shown.contains("page 1/"), "{code} {shown}");
    assert!(!shown.contains("--page N"), "{shown}");
    // A page with the code of another document.
    let (code, shown) = compare(&paper, &clean(coded())[..1], &paper.sealed, &[]);
    assert!(
        code == 1 && shown.contains("another document"),
        "{code} {shown}"
    );
}

#[test]
fn a_scan_that_cannot_be_compared_says_why() {
    let paper = coded();
    let sheet = paper::print(&paper.pdf, 0, 600);
    let picture = paper::capture(&sheet, 600, Capture::Scan, 0, &mut Rng::new(71));
    let first = paper.dir.join("layered.pdf");
    let text = "BT /F 12 Tf 100 500 Td (90.000.000) Tj ET";
    std::fs::write(&first, paper::scan_pdf(&picture, 595.0, text, "")).unwrap();
    let (code, shown) = compare(paper, &with_first(paper, &first), &paper.sealed, &[]);
    assert!(
        code == 3 && shown.contains("more than pictures"),
        "{code} {shown}"
    );

    let mut decoy = sheet.clone();
    paper::qr(&mut decoy, 600, 90.0, 270.0, "TEGASX");
    let scan = jpeg(&paper.dir.join("decoy.jpg"), &decoy, 81);
    let (code, shown) = compare(paper, &with_first(paper, &scan), &paper.sealed, &[]);
    assert!(
        code == 3 && shown.contains("page code that is not valid"),
        "{code} {shown}"
    );

    let encrypted = paper.dir.join("locked.pdf");
    std::fs::write(&encrypted, b"%PDF-1.7\ntrailer<</Encrypt 1 0 R>>\n%%EOF\n").unwrap();
    let (code, shown) = compare(paper, &[&encrypted], &paper.sealed, &[]);
    assert!(
        code == 2 && shown.contains("save the scan as PNG or JPEG"),
        "{code} {shown}"
    );
    let (code, shown) = compare(paper, &clean(paper), &encrypted, &[]);
    assert!(
        code == 2 && shown.contains("is encrypted"),
        "{code} {shown}"
    );
}

#[test]
fn print_moved_up_does_not_match() {
    let paper = coded();
    let mut sheet = paper::print(&paper.pdf, 0, 600);
    // As after a removed line: what is under it stands 6 mm higher.
    let (k, row) = (600.0 / 25.4, sheet.w * 3);
    let (from, to) = ((150.0 * k) as usize, sheet.h - (40.0 * k) as usize);
    let line = (6.0 * k) as usize;
    sheet
        .px
        .copy_within((from + line) * row..to * row, from * row);
    let scan = jpeg(&paper.dir.join("moved.jpg"), &sheet, 83);
    let out = paper.dir.join("moved");
    let scans = with_first(paper, &scan);
    let (code, shown) = compare(paper, &scans, &paper.sealed, &["-o", s(&out)]);
    assert!(
        code == 1 && shown.contains("does not match the original"),
        "{code} {shown}"
    );
    let report = std::fs::read_to_string(out.join("report.json")).unwrap();
    assert!(report.contains("\"does-not-match\""), "{report}");
}

#[test]
fn what_cannot_be_read_is_not_run() {
    let paper = coded();
    for (name, bytes) in [
        ("photo.heic", &b"\0\0\0\x18ftypheic"[..]),
        ("broken.jpg", &[0xff, 0xd8, 0xff, 0]),
        ("words.txt", b"hello"),
    ] {
        let path = paper.dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        let (code, shown) = compare(paper, &[&path], &paper.sealed, &[]);
        assert!(code == 2 && shown.contains(name), "{code} {shown}");
        let (code, shown) = compare(paper, &clean(paper), &path, &[]);
        assert_eq!(code, 2, "{shown}");
    }
    // A sealed file whose document was changed.
    let mut bytes = std::fs::read(&paper.sealed).unwrap();
    let at = bytes.windows(7).position(|w| w == b"221/PKS").unwrap();
    bytes[at + 2] = b'2';
    let changed = paper.dir.join("changed.tegasx");
    std::fs::write(&changed, bytes).unwrap();
    let (code, shown) = compare(paper, &clean(paper), &changed, &[]);
    assert_eq!(code, 2, "{shown}");
}
