//! Scan PDFs: the ordinary ones that are read, and hostile files that are not.
//! Every file is made here.

mod gen;

use std::io::Write;
use std::sync::OnceLock;

use gen::{Capture, Rng};
use tegas_paper::{check_pdf, Error, Kind, Limits, Options, Status, ENCRYPTED_PDF, UNREAD_FILTER};

/// The page of an A4 scan, in points.
const W: f64 = 595.0;
const H: f64 = 842.0;

struct Sample {
    pdf: Vec<u8>,
    /// A clean scan of page 1.
    jpeg: Vec<u8>,
}

fn sample() -> &'static Sample {
    static SAMPLE: OnceLock<Sample> = OnceLock::new();
    SAMPLE.get_or_init(|| {
        let pdf = gen::export(&gen::source("contract-pengadaan-id"), "straventa@1.0")
            .expect("the sample exports")
            .pdf;
        let sheet = gen::print(&pdf, 0, 600);
        let jpeg = gen::capture(&sheet, 600, Capture::Scan, 0, &mut Rng::new(91));
        Sample { pdf, jpeg }
    })
}

fn flate(data: &[u8]) -> Vec<u8> {
    let mut out = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    out.write_all(data).expect("in memory");
    out.finish().expect("in memory")
}

fn size() -> (u32, u32) {
    let picture = image::load_from_memory(&sample().jpeg).expect("a JPEG");
    (picture.width(), picture.height())
}

fn jpeg_object() -> Vec<u8> {
    let (w, h) = size();
    gen::stream(
        &format!(
            "/Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceRGB \
             /BitsPerComponent 8 /Filter /DCTDecode"
        ),
        &sample().jpeg,
    )
}

fn draw() -> String {
    format!("q {W} 0 0 {H} 0 0 cm /P Do Q\n")
}

/// The parts of a one-page scan PDF. Objects 1 to 6 are the catalog, the page
/// tree, the page, its content, the picture and a font; `more` are 7 and on.
struct Scan {
    catalog: String,
    page: String,
    contents: String,
    xobjects: String,
    /// More entries of the page tree's node.
    tree: String,
    /// More entries of the page's resources.
    resources: String,
    content: Vec<u8>,
    picture: Vec<u8>,
    more: Vec<Vec<u8>>,
}

impl Default for Scan {
    fn default() -> Self {
        Scan {
            catalog: String::new(),
            page: String::new(),
            contents: "4 0 R".into(),
            xobjects: "/P 5 0 R".into(),
            tree: String::new(),
            resources: String::new(),
            content: draw().into_bytes(),
            picture: jpeg_object(),
            more: Vec::new(),
        }
    }
}

impl Scan {
    fn drawing(content: &str) -> Scan {
        Scan {
            content: content.as_bytes().to_vec(),
            ..Scan::default()
        }
    }

    fn after(content: &str) -> Scan {
        Scan::drawing(&(draw() + content))
    }

    fn pdf(&self) -> Vec<u8> {
        let mut objects = vec![
            format!("<< /Type /Catalog /Pages 2 0 R {} >>", self.catalog).into_bytes(),
            format!("<< /Type /Pages /Kids [3 0 R] /Count 1 {} >>", self.tree).into_bytes(),
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {W} {H}] /Contents {} /Resources \
                 << /XObject << {} >> /Font << /F 6 0 R >> /ExtGState << /Fine << /ca 1 /BM \
                 /Normal >> /Gone << /ca 0 >> >> {} >> {} >>",
                self.contents, self.xobjects, self.resources, self.page
            )
            .into_bytes(),
            gen::stream("", &self.content),
            self.picture.clone(),
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec(),
        ];
        objects.extend(self.more.iter().cloned());
        gen::pdf_of(&objects)
    }
}

fn compare(reference: &[u8], scan: &[u8]) -> Result<tegas_paper::Report, Error> {
    let options = Options {
        page: Some(1),
        ..Options::default()
    };
    tegas_paper::compare(reference, scan, &options)
}

fn status(scan: &[u8]) -> Status {
    compare(&sample().pdf, scan).expect("readable").pages[0].status
}

/// A clean scan: compared, and nothing found.
fn clean(scan: &[u8], what: &str) {
    let report = compare(&sample().pdf, scan).expect("readable");
    let page = &report.pages[0];
    assert_eq!(page.status, Status::Compared, "{what}: {:?}", page.dpi);
    assert!(page.regions.is_empty(), "{what}: {:?}", page.regions);
}

/// The whole file is refused, soon, whether it is the scan or the original.
fn refused(file: &[u8]) -> Error {
    let started = std::time::Instant::now();
    let error = check_pdf(file, &Limits::default(), "the scan").expect_err("refused");
    assert!(compare(&sample().pdf, file).is_err(), "as the scan");
    assert!(compare(file, &sample().jpeg).is_err(), "as the original");
    assert!(started.elapsed().as_secs() < 30, "{:?}", started.elapsed());
    error
}

#[test]
fn ordinary_scans_are_read() {
    clean(&Scan::default().pdf(), "DCT");
    let text = "q /Fine gs BT 3 Tr /F 12 Tf 14 TL 0 Tc 100 Tz 100 500 Td (90.000.000) Tj \
                [(9) -20 <30>] TJ T* (a \\) b) ' 1 0 0 1 90 90 Tm 0 0 (c) \" ET Q\n\
                BT /F 9 Tf 3 Tr 0 -12 TD <39302E> Tj ET 0 g 1 0 0 RG";
    clean(&Scan::after(text).pdf(), "invisible text");

    let (w, h) = size();
    let rgb = image::load_from_memory(&sample().jpeg)
        .expect("a JPEG")
        .to_rgb8();
    let stored = |filter: &str, data: &[u8]| {
        gen::stream(
            &format!(
                "/Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceRGB \
                 /BitsPerComponent 8 /Filter {filter}"
            ),
            data,
        )
    };
    let flat = Scan {
        picture: stored("[/FlateDecode]", &flate(rgb.as_raw())),
        ..Scan::default()
    };
    clean(&flat.pdf(), "Flate");

    // The same picture, stored on its side and turned back on the page.
    let turned = image::imageops::rotate270(&rgb);
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 92)
        .encode_image(&turned)
        .expect("in memory");
    let sideways = Scan {
        content: format!("q 0 -{H} {W} 0 0 {H} cm /P Do Q").into_bytes(),
        picture: gen::stream(
            &format!(
                "/Subtype /Image /Width {h} /Height {w} /ColorSpace /DeviceRGB \
                 /BitsPerComponent 8 /Filter /DCTDecode"
            ),
            &jpeg,
        ),
        ..Scan::default()
    };
    clean(&sideways.pdf(), "turned 90 degrees");

    let split = Scan {
        contents: "[4 0 R 7 0 R]".into(),
        content: format!("q {W} 0 0 {H} 0 0 cm").into_bytes(),
        more: vec![gen::stream("", b"/P Do Q BT 3 Tr /F 9 Tf (x) Tj ET")],
        ..Scan::default()
    };
    clean(&split.pdf(), "two content streams");

    let mut document = lopdf::Document::load_mem(&Scan::default().pdf()).expect("a PDF");
    let mut packed = Vec::new();
    document.save_modern(&mut packed).expect("in memory");
    assert!(packed.windows(7).any(|w| w == b"/ObjStm"), "object streams");
    clean(&packed, "an object stream");

    let form = Scan {
        catalog: "/AcroForm << /Fields [] >>".into(),
        ..Scan::default()
    };
    clean(&form.pdf(), "an empty form");
}

/// What macOS writes for a scan (Quartz PDFContext), and marks that show
/// nothing.
#[test]
fn a_scan_written_by_macos_and_marked_content_are_read() {
    let quartz = format!("q Q q /Perceptual ri q {W} 0 0 {H} 0 0 cm /P Do Q Q");
    clean(&Scan::drawing(&quartz).pdf(), "Quartz");
    let marks = "1 i 0.5 w 1 J 1 j 10 M [3 2] 0 d /Artifact BMC /Span << /MCID 0 /Lang (id) \
                 /A [1 true null << /B /C >>] >> BDC BT 3 Tr /F 9 Tf (x) Tj ET EMC /P /Plain DP \
                 /Tag MP EMC";
    // `/Plain` is a property list of the resources.
    clean(
        &with_properties(&Scan::after(marks).pdf()),
        "marked content",
    );

    let not = |content: &str| {
        let scan = with_properties(&Scan::after(content).pdf());
        assert_eq!(status(&scan), Status::NotPictures, "{content}");
    };
    not("/OC /Plain BDC EMC");
    not("/OC BMC EMC");
    not("/O#43 /Plain BDC EMC");
    not("/Span /Layer BDC EMC");
    not("/Span /Member BDC EMC");
    not("/Span /Gone BDC EMC");
    not("/Span << /OC /Plain >> BDC EMC");
    not("/Span << /A << /Type /OCMD >> >> BDC EMC");
    not("/Span << /A 1 0 R >> BDC EMC");
    not("/Span BMC");
    not("EMC");
    not("1 2 w");
    not("[(a)] 0 d");
}

/// Adds `Properties` to the resources of a page of [`Scan`].
fn with_properties(pdf: &[u8]) -> Vec<u8> {
    let mut document = lopdf::Document::load_mem(pdf).expect("a PDF");
    let page = *document.get_pages().get(&1).expect("a page");
    let entry = |value: &str| {
        let mut d = lopdf::Dictionary::new();
        d.set("Type", lopdf::Object::Name(value.into()));
        lopdf::Object::Dictionary(d)
    };
    let mut all = lopdf::Dictionary::new();
    all.set("Plain", entry("Something"));
    all.set("Layer", entry("OCG"));
    all.set("Member", entry("OCMD"));
    let page = document.get_dictionary_mut(page).expect("a page");
    let resources = page.get_mut(b"Resources").expect("resources");
    resources
        .as_dict_mut()
        .expect("a dictionary")
        .set("Properties", all);
    let mut out = Vec::new();
    document.save_to(&mut out).expect("in memory");
    out
}

#[test]
fn an_open_action_may_only_go_to_a_place() {
    let with = |action: &str| {
        status(
            &Scan {
                catalog: format!("/OpenAction {action}"),
                ..Scan::default()
            }
            .pdf(),
        )
    };
    for action in [
        "[3 0 R /Fit]",
        "[3 0 R /XYZ null null 0]",
        "<< /S /GoTo /D [3 0 R /FitH 800] >>",
    ] {
        assert_eq!(with(action), Status::Compared, "{action}");
    }
    for action in [
        "<< /S /JavaScript /JS (x) >>",
        "<< /S /GoTo /D [3 0 R /Fit] /Next << /S /JavaScript /JS (x) >> >>",
        "<< /S /Launch >>",
        "[3 0 R /JavaScript]",
        "99 0 R",
        "(place)",
    ] {
        assert_eq!(with(action), Status::NotPictures, "{action}");
    }
}

/// Group 4 fax data: white lines of `width` with a black square of 64 pixels.
fn fax(height: u32) -> Vec<u8> {
    let mut bits = String::new();
    for y in 0..height {
        bits += match y {
            // Horizontal mode: white 64, black 64, then to the end.
            100 => "0011101100110101000000111100001101111",
            101..=163 => "111",
            // Pass over the square.
            164 => "00011",
            _ => "1",
        };
    }
    bits += "000000000001000000000001";
    bits.as_bytes()
        .chunks(8)
        .map(|c| (0..8).fold(0, |b, i| b << 1 | u8::from(c.get(i) == Some(&b'1'))))
        .collect()
}

#[test]
fn a_fax_scan_is_read() {
    let (w, h) = size();
    let scan = Scan {
        picture: gen::stream(
            &format!(
                "/Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceGray /BitsPerComponent 1 \
                 /Filter /CCITTFaxDecode /DecodeParms << /K -1 /Columns {w} /Rows {h} >>"
            ),
            &fax(h),
        ),
        ..Scan::default()
    };
    // It is nearly blank, so it is far from the original: but it was decoded
    // and compared.
    assert!(
        matches!(status(&scan.pdf()), Status::Compared | Status::NotMatched),
        "{:?}",
        status(&scan.pdf())
    );
}

/// Each of these leaves something that another reader could show.
#[test]
fn a_page_that_is_not_one_picture_is_not_compared() {
    let not =
        |scan: Scan, what: &str| assert_eq!(status(&scan.pdf()), Status::NotPictures, "{what}");
    let text = "BT /F 12 Tf 100 500 Td (90.000.000) Tj ET";
    // S1: an operator with more operands than hayro keeps, and one with too few.
    let many = format!("1 2 3 4 5 6 7 8 9 10 11 n {text}");
    not(Scan::after(&many), "surplus operands");
    not(
        Scan::after(&format!("1 m {text}")),
        "a path with one number",
    );
    not(Scan::after(&format!("1 Tc 2 {text}")), "a number left over");
    not(
        Scan::after("BT 3 Tr /F 9 Tf (x) Tj ET 5"),
        "bytes left over",
    );
    not(Scan::after("q"), "q without Q");
    not(Scan::after("Q"), "Q without q");
    not(Scan::after("% a comment"), "a comment");
    not(
        Scan::after("q BT 3 Tr ET Q BT /F 9 Tf (x) Tj ET"),
        "Tr ends with Q",
    );
    not(Scan::after("/Gone gs BT 3 Tr ET"), "see-through");
    not(Scan::after("/Pattern cs"), "a pattern");
    not(
        Scan::after("BI /W 1 /H 1 /BPC 8 /CS /G ID x EI"),
        "an inline picture",
    );
    not(Scan::drawing("q 595 0 0 842 0 0 cm Q"), "no picture");
    not(Scan::drawing("q -595 0 0 842 595 0 cm /P Do Q"), "mirrored");
    not(Scan::drawing("q 595 90 0 842 0 0 cm /P Do Q"), "slanted");

    // S2: what does not resolve.
    let note = b"<< /Type /Annot /Subtype /Square /Rect [100 500 180 520] /IC [1 1 1] >>";
    not(
        Scan {
            page: "/Annots [99 0 R 7 0 R]".into(),
            more: vec![note.to_vec()],
            ..Scan::default()
        },
        "a note after a missing one",
    );
    not(
        Scan {
            contents: "[4 0 R 99 0 R 7 0 R]".into(),
            more: vec![gen::stream("", text.as_bytes())],
            ..Scan::default()
        },
        "content after a missing part",
    );
    not(Scan::after("/Fm Do"), "a drawing that is not there");

    // S7 and S9: a second picture, whatever it is.
    let second = gen::stream(
        "/Subtype /Image /Width 100 /Height 40 /ColorSpace /DeviceGray /BitsPerComponent 8 \
         /Filter /FlateDecode /DecodeParms << /Predictor 3 >>",
        &flate(&[255; 4000]),
    );
    not(
        Scan {
            content: (draw() + "q 100 0 0 40 90 500 cm /Q Do Q").into_bytes(),
            xobjects: "/P 5 0 R /Q 7 0 R".into(),
            more: vec![second],
            ..Scan::default()
        },
        "a second picture",
    );
    not(
        Scan::after("q 595 0 0 842 0 0 cm /P Do Q"),
        "the picture twice",
    );
    // S7: one picture that cannot be decoded.
    let (w, h) = size();
    not(
        Scan {
            picture: gen::stream(
                &format!(
                    "/Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceGray \
                     /BitsPerComponent 8 /Filter /FlateDecode /DecodeParms << /Predictor 3 >>"
                ),
                &flate(&[255; 4000]),
            ),
            ..Scan::default()
        },
        "a picture that cannot be decoded",
    );
    // S3: a picture that says another size than its own bytes.
    not(
        Scan {
            picture: gen::stream(
                &format!(
                    "/Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB \
                     /BitsPerComponent 8 /Filter /DCTDecode",
                    w * 2,
                    h * 2
                ),
                &sample().jpeg,
            ),
            ..Scan::default()
        },
        "a JPEG under a larger size",
    );
    not(
        Scan {
            picture: gen::stream(
                &format!(
                    "/Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceRGB \
                     /BitsPerComponent 8 /Filter /DCTDecode /SMask 5 0 R"
                ),
                &sample().jpeg,
            ),
            ..Scan::default()
        },
        "a mask",
    );

    // S8 and Q4: a form, layers or a script.
    for (catalog, what) in [
        ("/AcroForm << /Fields [] /XFA 5 0 R >>", "XFA"),
        ("/AcroForm << /Fields [] /X#46A 5 0 R >>", "XFA, escaped"),
        ("/AcroForm << /Fields [6 0 R] >>", "a field"),
        ("/AcroForm 99 0 R", "a form that is not there"),
        ("/OCProperties << >>", "layers"),
        ("/NeedsRendering true", "rendering"),
        ("/OpenAction << /S /JavaScript /JS (x) >>", "a script"),
        ("/Names << /JavaScript << >> >>", "named scripts"),
    ] {
        let scan = Scan {
            catalog: catalog.into(),
            ..Scan::default()
        };
        not(scan, what);
    }
}

/// S8: the form stands in a compressed object stream, where its bytes are not
/// in the file.
#[test]
fn a_form_in_an_object_stream_is_found() {
    let scan = Scan {
        catalog: "/AcroForm 7 0 R".into(),
        more: vec![b"<< /Fields [] /XFA 5 0 R >>".to_vec()],
        ..Scan::default()
    };
    let mut document = lopdf::Document::load_mem(&scan.pdf()).expect("a PDF");
    let mut packed = Vec::new();
    document.save_modern(&mut packed).expect("in memory");
    assert!(!packed.windows(4).any(|w| w == b"/XFA"));
    assert_eq!(status(&packed), Status::NotPictures);
}

/// S10: 20 mm were cut off the left side of the scan, and the rest placed where
/// it was on a full A4 page.
#[test]
fn a_cropped_scan_on_a_full_page_is_unclear_where_it_was_cut() {
    let part = gen::crop_left(&sample().jpeg, 20.0);
    let (w, h) = size();
    let cut = w - image::load_from_memory(&part).expect("a JPEG").width();
    let left = f64::from(cut) / f64::from(w) * W;
    let scan = Scan {
        content: format!("q {} 0 0 {H} {left} 0 cm /P Do Q", W - left).into_bytes(),
        picture: gen::stream(
            &format!(
                "/Subtype /Image /Width {} /Height {h} /ColorSpace /DeviceRGB /BitsPerComponent 8 \
                 /Filter /DCTDecode",
                w - cut
            ),
            &part,
        ),
        ..Scan::default()
    };
    let report = compare(&sample().pdf, &scan.pdf()).expect("readable");
    let page = &report.pages[0];
    assert!(
        gen::over(&page.regions, [6.0, 60.0, 14.0, 200.0], &[Kind::Unclear]),
        "{:?} {:?}",
        page.status,
        page.regions
    );
}

#[test]
fn two_forms_of_a_key_and_a_stream_in_another_file_are_refused() {
    // S3, both files of the finding.
    for sizes in [
        "/Width 10 /Height 10 /W 100000 /H 100000",
        "/Width 2480 /Height 3508 /W 800 /H 1132",
    ] {
        let picture = gen::stream(
            &format!("/Subtype /Image {sizes} /BitsPerComponent 1 /ColorSpace /DeviceGray"),
            b"",
        );
        let scan = Scan {
            picture,
            ..Scan::default()
        };
        assert!(matches!(refused(&scan.pdf()), Error::Unreadable(_)));
    }
    // S2: a form that hayro would not read.
    let scan = Scan {
        content: (draw() + "/Fm Do").into_bytes(),
        xobjects: "/P 5 0 R /Fm 7 0 R".into(),
        more: vec![gen::stream(
            "/Subtype /Form /BBox [0 0 9 9] /F []",
            b"BT ET",
        )],
        ..Scan::default()
    };
    refused(&scan.pdf());
    // The parameters of the first of two filters.
    let wide = Scan {
        more: vec![gen::stream(
            "/Filter [/FlateDecode /FlateDecode] /DecodeParms [<< /Columns 9000000 >> null]",
            &flate(&flate(b"x")),
        )],
        ..Scan::default()
    };
    refused(&wide.pdf());
}

#[test]
fn inline_pictures_are_bounded() {
    // S4: a few megabytes that inflate to gigabytes.
    let mut content = b"BI /W 10 /H 10 /BPC 8 /CS /G /F /Fl ID ".to_vec();
    content.extend(flate(&vec![0; 20 << 20]));
    content.extend(b" EI");
    let scan = Scan {
        content,
        ..Scan::default()
    };
    assert_eq!(refused(&scan.pdf()), Error::Unreadable(UNREAD_FILTER));
    let large = Scan::after("BI /W 100000 /H 100000 /BPC 8 /CS /G ID x EI");
    assert!(matches!(refused(&large.pdf()), Error::TooLarge(_)));
    // Behind a first picture, where a reader could end elsewhere.
    let second = Scan::after("BI /W 1 /H 1 ID (x EI BI /W 90000 /H 90000 ID y EI");
    refused(&second.pdf());
    // A small one without a filter is fine in an original.
    let small = Scan::after("BI /W 1 /H 1 /BPC 8 /CS /G ID x EI");
    assert_eq!(check_pdf(&small.pdf(), &Limits::default(), "x"), Ok(()));
}

#[test]
fn what_hayro_would_read_and_the_bounds_would_not_is_refused() {
    // S5 (1): an object number of 15 digits.
    let mut long = Scan::default().pdf();
    long.extend(
        b"000000000000005 0 obj << /Subtype /Image /Width 100000 /Height 100000 \
          /BitsPerComponent 1 >>\nendobj\n",
    );
    refused(&long);
    let mut real = Scan::default().pdf();
    real.extend(b"7.0 0 obj 100000 endobj\n");
    refused(&real);
    // (2): a stream inside an object stream.
    let inner =
        b"<< /Subtype /Image /Width 100000 /Height 100000 /Length 0 >>\nstream\n\nendstream";
    let mut body = b"9 0 ".to_vec();
    body.extend(inner);
    let packed = Scan {
        more: vec![gen::stream(
            "/Type /ObjStm /N 1 /First 4 /Filter /FlateDecode",
            &flate(&body),
        )],
        ..Scan::default()
    };
    refused(&packed.pdf());
    // An object stream under a filter for pictures would not be read here.
    let hidden = Scan {
        more: vec![gen::stream(
            "/Type /ObjStm /N 1 /First 4 /Width 1 /Height 1 /Filter /DCTDecode",
            &sample().jpeg,
        )],
        ..Scan::default()
    };
    refused(&hidden.pdf());
    // (3): a stored block with a wrong length check, then a bomb: only a
    // lenient decoder goes on.
    let mut broken = vec![0x78, 0x9c, 0x00, 0x01, 0x00, 0x00, 0x00, b'x'];
    broken.extend(&flate(&vec![0; 1 << 20])[2..]);
    let bomb = Scan {
        more: vec![gen::stream("/Filter /FlateDecode", &broken)],
        ..Scan::default()
    };
    assert!(matches!(refused(&bomb.pdf()), Error::Unreadable(_)));
    // (4): encryption under an escaped name.
    let pdf = String::from_utf8_lossy(&gen::pdf_of(&[b"<< /Type /Catalog >>".to_vec()]))
        .replace("/Root 1 0 R", "/Root 1 0 R /Encr#79pt 1 0 R");
    assert_eq!(
        check_pdf(pdf.as_bytes(), &Limits::default(), "x"),
        Err(Error::Unreadable(ENCRYPTED_PDF))
    );
}

#[test]
fn deep_or_endless_work_is_refused_soon() {
    // S11 (1): a million brackets.
    let mut deep = b"<< /A ".to_vec();
    deep.extend(vec![b'['; 1_000_000]);
    let scan = Scan {
        more: vec![deep],
        ..Scan::default()
    };
    refused(&scan.pdf());
    let mut content = vec![b'['; 1_000_000];
    content.push(b' ');
    let scan = Scan {
        content,
        ..Scan::default()
    };
    refused(&scan.pdf());
    // (2): 800 000 headers, each with a string that never closes.
    let mut open = b"%PDF-1.7\n".to_vec();
    open.extend(b"1 0 obj<</A(".repeat(800_000));
    refused(&open);
    let mut open = b"%PDF-1.7\n".to_vec();
    for i in 0..300_000 {
        open.extend(format!("{i} 0 obj<</A(").bytes());
    }
    refused(&open);
    // (3): a form of 20 MB, drawn 100 000 times.
    let form = Scan {
        content: (draw() + &"/Fm Do ".repeat(100_000)).into_bytes(),
        xobjects: "/P 5 0 R /Fm 7 0 R".into(),
        more: vec![gen::stream(
            "/Subtype /Form /BBox [0 0 9 9] /Filter /FlateDecode",
            &flate(&vec![b' '; 20 << 20]),
        )],
        ..Scan::default()
    };
    let started = std::time::Instant::now();
    assert_eq!(status(&form.pdf()), Status::NotPictures);
    assert!(matches!(
        compare(&form.pdf(), &sample().jpeg),
        Err(Error::TooLarge("the original PDF"))
    ));
    assert!(started.elapsed().as_secs() < 30, "{:?}", started.elapsed());
}

/// S7: the original is not drawn in part either.
#[test]
fn an_original_with_a_picture_that_cannot_be_decoded_is_an_error() {
    let scan = Scan {
        picture: gen::stream(
            "/Subtype /Image /Width 100 /Height 100 /ColorSpace /DeviceGray /BitsPerComponent 8 \
             /Filter /FlateDecode /DecodeParms << /Predictor 3 >>",
            &flate(&[255; 100]),
        ),
        ..Scan::default()
    };
    assert_eq!(
        compare(&scan.pdf(), &blank()).map(|_| ()),
        Err(Error::Unreadable("the original PDF"))
    );
}

/// A clean scan, resized to `w` by `h` pixels.
fn resized(w: u32, h: u32) -> image::RgbImage {
    let picture = image::load_from_memory(&sample().jpeg)
        .expect("a JPEG")
        .to_rgb8();
    image::imageops::resize(&picture, w, h, image::imageops::FilterType::Triangle)
}

fn encoded(picture: &image::RgbImage, format: image::ImageFormat) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut out, format).expect("in memory");
    out.into_inner()
}

fn gray_flate(w: u32, h: u32, rows: u32) -> Vec<u8> {
    gen::stream(
        &format!(
            "/Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceGray /BitsPerComponent 8 \
             /Filter /FlateDecode"
        ),
        &flate(&vec![255; (w * rows) as usize]),
    )
}

/// B1: rows that are not there would be drawn as blank paper, and count as
/// seen.
#[test]
fn a_picture_without_all_its_rows_is_not_compared() {
    let (w, h) = size();
    let cases = [
        (
            "a fax that ends at row 2000",
            gen::stream(
                &format!(
                    "/Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceGray \
                     /BitsPerComponent 1 /Filter /CCITTFaxDecode /DecodeParms << /K -1 \
                     /Columns {w} /Rows {h} >>"
                ),
                &fax(2000),
            ),
        ),
        ("2000 rows of Flate", gray_flate(w, h, 2000)),
        ("a JPEG cut short", {
            let mut cut = sample().jpeg[..sample().jpeg.len() / 2].to_vec();
            cut.extend([0xff, 0xd9]);
            gen::stream(
                &format!(
                    "/Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceRGB \
                     /BitsPerComponent 8 /Filter /DCTDecode"
                ),
                &cut,
            )
        }),
    ];
    for (what, picture) in cases {
        let scan = Scan {
            picture,
            ..Scan::default()
        };
        assert_eq!(status(&scan.pdf()), Status::NotPictures, "{what}");
        // Nor is it taken as an original.
        assert_eq!(
            compare(&scan.pdf(), &blank()).map(|_| ()),
            Err(Error::Unreadable("the original PDF")),
            "{what}"
        );
    }
}

/// B2: a colour space of very many colours, however it is written.
#[test]
fn a_device_n_colour_space_is_refused_wherever_it_hides() {
    let device_n = "[/DeviceN [/a /b] /DeviceRGB 1 0 R]";
    let long = format!("[{}/DeviceN [/a] /DeviceRGB 1 0 R]", " ".repeat(60));
    for space in [
        format!("[/Indexed {device_n} 1 <00>]"),
        "[/Device#4e [/a] /DeviceRGB 1 0 R]".into(),
        long,
        "<< /CS [/Pattern [/DeviceN [/a] /DeviceRGB 1 0 R]] >>".into(),
        "[8 0 R [/a] /DeviceRGB 1 0 R]".into(),
    ] {
        let scan = Scan {
            more: vec![space.clone().into_bytes(), b"/DeviceN".to_vec()],
            ..Scan::default()
        };
        assert!(
            matches!(refused(&scan.pdf()), Error::Unreadable(_)),
            "{space}"
        );
    }
    // In the picture's own dictionary.
    let own = Scan {
        picture: gen::stream(
            &format!(
                "/Subtype /Image /Width 9 /Height 9 /BitsPerComponent 1 \
                 /ColorSpace [/Indexed {device_n} 1 <00>]"
            ),
            &[0; 18],
        ),
        ..Scan::default()
    };
    assert!(matches!(refused(&own.pdf()), Error::Unreadable(_)));
    // Behind a reference into an object stream.
    let scan = Scan {
        picture: gen::stream(
            "/Subtype /Image /Width 9 /Height 9 /BitsPerComponent 8 /ColorSpace 7 0 R",
            &[0; 81],
        ),
        more: vec![device_n.as_bytes().to_vec()],
        ..Scan::default()
    };
    let mut document = lopdf::Document::load_mem(&scan.pdf()).expect("a PDF");
    let mut packed = Vec::new();
    document.save_modern(&mut packed).expect("in memory");
    assert!(!packed.windows(7).any(|w| w == b"DeviceN"));
    refused(&packed);
    // In an inline picture.
    let inline = Scan::after("BI /W 1 /H 1 /BPC 8 /CS [/I /Device#4e 1 <00>] ID x EI");
    refused(&inline.pdf());
}

/// F1: content that no `Do` reaches, under a key that keeps the first check
/// off it.
#[test]
fn patterns_letters_and_notes_of_an_original_are_bounded() {
    let mut content = b"BI /W 10 /H 10 /BPC 8 /CS /G /F /Fl ID ".to_vec();
    content.extend(flate(&vec![0; 20 << 20]));
    content.extend(b" EI");
    let bomb = gen::stream(
        "/Length1 9 /PatternType 1 /BBox [0 0 9 9] /XStep 9 /YStep 9",
        &content,
    );
    let pattern = Scan {
        resources: "/Pattern << /T 7 0 R >>".into(),
        more: vec![bomb.clone()],
        ..Scan::default()
    }
    .pdf();
    let font = Scan {
        resources: "/Font << /G 8 0 R >>".into(),
        more: vec![
            bomb.clone(),
            b"<< /Type /Font /Subtype /Type3 /CharProcs << /a 7 0 R >> >>".to_vec(),
        ],
        ..Scan::default()
    }
    .pdf();
    let note = Scan {
        page: "/Annots [<< /Subtype /Square /Rect [0 0 9 9] /AP << /N 7 0 R >> >>]".into(),
        more: vec![bomb],
        ..Scan::default()
    }
    .pdf();
    for (what, file) in [("pattern", pattern), ("letter", font), ("note", note)] {
        let started = std::time::Instant::now();
        assert_eq!(
            compare(&file, &blank()).map(|_| ()),
            Err(Error::Unreadable(UNREAD_FILTER)),
            "{what}"
        );
        assert!(started.elapsed().as_secs() < 30, "{what}");
    }
}

/// F2: one picture drawn very many times.
#[test]
fn an_original_that_draws_a_picture_very_often_is_refused() {
    let file = Scan {
        content: "/P Do ".repeat(100_000).into_bytes(),
        ..Scan::default()
    };
    let started = std::time::Instant::now();
    assert_eq!(
        compare(&file.pdf(), &blank()).map(|_| ()),
        Err(Error::TooLarge("the original PDF"))
    );
    assert!(started.elapsed().as_secs() < 30);
}

/// F3: the fewer dots count.
#[test]
fn a_picture_coarse_one_way_is_not_a_fine_one() {
    let fax = encoded(&resized(1728, 1146), image::ImageFormat::Png);
    assert_eq!(status(&fax), Status::TooCoarse, "209 x 98 dpi");
    let flat = encoded(&resized(2480, 1170), image::ImageFormat::Jpeg);
    let page = &compare(&sample().pdf, &flat).expect("readable").pages[0];
    assert_ne!(page.status, Status::Compared, "300 x 100: {:?}", page.dpi);
    // The same picture inside a PDF.
    let scan = Scan {
        picture: gen::stream(
            "/Subtype /Image /Width 2480 /Height 1170 /ColorSpace /DeviceRGB /BitsPerComponent 8 \
             /Filter /DCTDecode",
            &flat,
        ),
        ..Scan::default()
    };
    assert_ne!(status(&scan.pdf()), Status::Compared);
}

/// F4, F5, M1, M6: pictures that are given as they are.
#[test]
fn pictures_that_hide_or_lack_something_are_refused() {
    let fail = |file: &[u8]| {
        let started = std::time::Instant::now();
        let error = compare(&sample().pdf, file)
            .map(|_| ())
            .expect_err("refused");
        assert!(started.elapsed().as_secs() < 10);
        error
    };
    let mut see_through = image::RgbaImage::from_pixel(600, 800, image::Rgba([255; 4]));
    see_through.put_pixel(9, 9, image::Rgba([0, 0, 0, 254]));
    let mut png = std::io::Cursor::new(Vec::new());
    see_through
        .write_to(&mut png, image::ImageFormat::Png)
        .expect("in memory");
    assert!(matches!(fail(&png.into_inner()), Error::Unreadable(_)));

    // A JPEG that says it has no rows.
    let mut none = sample().jpeg.clone();
    let frame = none
        .windows(2)
        .position(|w| w == [0xff, 0xc0])
        .expect("a frame");
    none[frame + 5..frame + 9].copy_from_slice(&[0, 0, 0xff, 0xff]);
    assert!(matches!(fail(&none), Error::Unreadable(_)));
    let (w, _) = size();
    let scan = Scan {
        picture: gen::stream(
            &format!(
                "/Subtype /Image /Width {w} /Height 1 /ColorSpace /DeviceRGB /BitsPerComponent 8 \
                 /Filter /DCTDecode"
            ),
            &none,
        ),
        ..Scan::default()
    };
    refused(&scan.pdf());

    let cut = &sample().jpeg[..sample().jpeg.len() / 2];
    assert!(matches!(fail(cut), Error::Unreadable(_)), "cut short");

    // An animated PNG whose first frame covers a quarter of it.
    let chunk = |kind: &[u8], data: &[u8]| {
        let mut all = kind.to_vec();
        all.extend(data);
        let mut out = (data.len() as u32).to_be_bytes().to_vec();
        out.extend(&all);
        let mut crc = flate2::Crc::new();
        crc.update(&all);
        out.extend(crc.sum().to_be_bytes());
        out
    };
    let number = |n: u32| n.to_be_bytes();
    let mut animated = b"\x89PNG\r\n\x1a\n".to_vec();
    animated.extend(chunk(
        b"IHDR",
        &[&number(600)[..], &number(800), &[8, 0, 0, 0, 0]].concat(),
    ));
    animated.extend(chunk(b"acTL", &[number(1), number(0)].concat()));
    let frame = [0, 300, 400, 0, 0].map(number).concat();
    animated.extend(chunk(b"fcTL", &[&frame[..], &[0, 1, 0, 1, 0, 0]].concat()));
    animated.extend(chunk(b"IDAT", &flate(&vec![0; 301 * 400])));
    animated.extend(chunk(b"IEND", b""));
    assert!(matches!(fail(&animated), Error::Unreadable(_)), "animated");
}

/// M2: one page of a file, judged in the file itself.
#[test]
fn one_page_of_a_scan_is_compared_alone() {
    let mut document = lopdf::Document::load_mem(&Scan::default().pdf()).expect("a PDF");
    let first = *document.get_pages().get(&1).expect("a page");
    let copy = document.get_dictionary(first).expect("a page").clone();
    let second = document.add_object(copy);
    let tree = document.get_dictionary_mut((2, 0)).expect("the tree");
    tree.set("Kids", vec![lopdf::Object::Reference(first), second.into()]);
    tree.set("Count", 2);
    let mut scan = Vec::new();
    document.save_to(&mut scan).expect("in memory");
    let options = Options {
        page: Some(1),
        only: Some(1),
        ..Options::default()
    };
    let report = tegas_paper::compare(&sample().pdf, &scan, &options).expect("readable");
    // The second page of the file, taken for page 2, which it is not.
    assert_eq!(report.pages.len(), 1);
    assert_eq!(report.pages[0].code.as_ref().map(|c| c.page), Some(1));
}

/// M3: a number that wraps in one reader.
#[test]
fn a_number_of_very_many_digits_is_refused() {
    let scan = Scan::drawing("q 18446744073709552211 0 0 842 0 0 cm /P Do Q");
    assert_eq!(status(&scan.pdf()), Status::NotPictures);
    let scan = Scan::drawing("q 595.000000000000000001 0 0 842 0 0 cm /P Do Q");
    assert_eq!(status(&scan.pdf()), Status::NotPictures);
}

fn blank() -> Vec<u8> {
    let white = image::RgbImage::from_pixel(1240, 1754, image::Rgb([255; 3]));
    encoded(&white, image::ImageFormat::Jpeg)
}

/// An object stream of `header` and `bodies`, as object 7 of a scan. No
/// reference goes to what is in it: it is read all the same.
fn object_stream(n: usize, header: &str, bodies: &str) -> Vec<u8> {
    Scan {
        more: vec![gen::stream(
            &format!("/Type /ObjStm /N {n} /First {}", header.len()),
            format!("{header}{bodies}").as_bytes(),
        )],
        ..Scan::default()
    }
    .pdf()
}

/// B2: an object stream is read strictly, or the file is refused.
#[test]
fn an_object_stream_that_readers_could_take_in_two_ways_is_refused() {
    let hidden = "[/Indexed [/DeviceN [/a] /DeviceRGB 1 0 R] 1 <00>]";
    let cases = [
        // (a) an offset that points before the object.
        (1, "8 0 ", format!("  {hidden}")),
        (1, "8 0 ", format!("% a comment\n{hidden}")),
        (1, "8 0 ", "% a comment\n<< /A 1 >>".to_string()),
        // (b) an entry that does not fit, with more after it.
        (3, "8 0 9 4294967296 10 2 ", "1 2".to_string()),
        (2, "8 0 ", "1".to_string()),
        (1, "8 0 9 2 ", "1 2".to_string()),
        (2, "8 0 8 2 ", "1 2".to_string()),
        (2, "8 0 9 0 ", "1 2".to_string()),
        (2, "8 2 9 4 ", "xx1 2".to_string()),
        (1, "8 0 ", "1 2".to_string()),
        // The offset would run into the first object.
        (1, "8 0", "1".to_string()),
        // (c) the number that the header gives is not the one the index does.
        (1, "99 0 ", "/DeviceN".to_string()),
        (1, "99 0 ", "<< /CS /Device#4e >>".to_string()),
        (1, "99 0 ", hidden.to_string()),
    ];
    for (n, header, bodies) in cases {
        let file = object_stream(n, header, &bodies);
        assert!(
            matches!(refused(&file), Error::Unreadable(_)),
            "{header}{bodies}"
        );
    }
}

/// What writers put in object streams passes: one space or a new line between
/// the offsets and between the objects, or nothing between two that cannot run
/// together. These are made by hand, after lopdf, Word, pdfTeX and Ghostscript.
#[test]
fn ordinary_object_streams_are_read() {
    let layouts = [
        (2, "8 0 9 10 ", "<</A 1>> \n[/B (c d) 2 0 R]"),
        (2, "8 0\n9 9\n", "<</A 1>>\n<</B [1.5 -2 true null]>>\n"),
        (3, "8 0 9 8 10 13 ", "<</A 1>>[/Bc]/Name"),
        (3, "8 0 9 3 10 9 ", "12 (text) <AB>"),
        (1, "8 0\r\n", "  << /Type /Page0 >>\r\n"),
    ];
    for (n, header, bodies) in layouts {
        let file = object_stream(n, header, bodies);
        let result = compare(&file, &blank()).map(|_| ());
        assert_eq!(result, Ok(()), "{header}{bodies}");
    }
    // As lopdf writes it.
    let mut document = lopdf::Document::load_mem(&Scan::default().pdf()).expect("a PDF");
    let mut packed = Vec::new();
    document.save_modern(&mut packed).expect("in memory");
    assert!(packed.windows(6).any(|w| w == b"ObjStm"));
    assert_eq!(compare(&packed, &blank()).map(|_| ()), Ok(()));
}

/// F1: what hayro finds in the resources of a node above the page, in one of
/// two fonts written in one object, and in a font that a graphics state sets.
#[test]
fn every_way_to_a_letter_or_a_pattern_is_walked() {
    let mut content = b"BI /W 10 /H 10 /BPC 8 /CS /G /F /Fl ID ".to_vec();
    content.extend(flate(&vec![0; 20 << 20]));
    content.extend(b" EI");
    let bomb = gen::stream(
        "/Length1 9 /PatternType 1 /BBox [0 0 9 9] /XStep 9 /YStep 9",
        &content,
    );
    let type3 = |procs: &str| format!("<< /Type /Font /Subtype /Type3 /CharProcs << {procs} >> >>");
    let in_form = |resources: String| Scan {
        xobjects: "/P 5 0 R /X 8 0 R".into(),
        more: vec![
            bomb.clone(),
            gen::stream(
                &format!("/Subtype /Form /BBox [0 0 9 9] /Resources << {resources} >>"),
                b"",
            ),
        ],
        ..Scan::default()
    };
    let inherited = Scan {
        tree: "/Resources << /Pattern << /T 7 0 R >> >>".into(),
        more: vec![bomb.clone()],
        ..Scan::default()
    };
    let two_fonts = in_form(format!(
        "/Font << /A {} /B {} >>",
        type3(""),
        type3("/a 7 0 R")
    ));
    let set_font = in_form(format!(
        "/ExtGState << /E << /Font [{} 12] >> >>",
        type3("/a 7 0 R")
    ));
    for (what, scan) in [
        ("inherited", inherited),
        ("two direct fonts", two_fonts),
        ("a font of a graphics state", set_font),
    ] {
        assert_eq!(
            compare(&scan.pdf(), &blank()).map(|_| ()),
            Err(Error::Unreadable(UNREAD_FILTER)),
            "{what}"
        );
    }
}
