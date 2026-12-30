//! A small set of made-up paper, for every run. `large.rs` measures.

mod gen;

use gen::{Capture, Pen, Rng};
use tegas_paper::{Code, Error, Kind, Options, Status};

fn document() -> (String, gen::Doc) {
    let source = gen::source("contract-pengadaan-id");
    let doc = gen::export(&source, "straventa@1.0").expect("the sample exports");
    (source, doc)
}

#[test]
fn clean_pages_and_turns() {
    let (_, gen::Doc { pdf, .. }) = document();
    let sheet = gen::print(&pdf, 0, 600);
    for (seed, how, turns) in [
        (1, Capture::Scan, 0),
        (2, Capture::Phone, 1),
        (3, Capture::Scan, 2),
        (4, Capture::Scan200, 3),
    ] {
        let scan = gen::capture(&sheet, 600, how, turns, &mut Rng::new(seed));
        let page = gen::compare(&pdf, &scan);
        let want = if how == Capture::Scan200 {
            Status::ComparedCoarse
        } else {
            Status::Compared
        };
        assert_eq!(page.status, want, "{how:?} turned {turns}: {:?}", page.dpi);
        assert_eq!(page.page, Some(1));
        assert!(
            page.regions.is_empty(),
            "{how:?} turned {turns}: {:?}",
            page.regions
        );
        assert!(page.marked.is_some_and(|m| m.starts_with(b"\x89PNG")));
    }
}

#[test]
fn a_changed_digit_is_different() {
    let (source, doc) = document();
    let pdf = doc.pdf.clone();
    let sheet = gen::print(&pdf, 0, 600);
    let edited = source.replacen("Jalan Contoh 2, Sidoarjo", "Jalan Contoh 7, Sidoarjo", 1);
    // The forger copied the code of the original along.
    let other = gen::forge(&edited, "straventa@1.0", &doc).expect("the edit exports");
    let changed = gen::print(&other, 0, 600);
    let place = gen::changed(&sheet, &changed, 600).expect("page 1 changed");
    let page = gen::compare(
        &pdf,
        &gen::capture(&changed, 600, Capture::Scan, 0, &mut Rng::new(5)),
    );
    assert!(
        gen::over(&page.regions, place, &[Kind::Different]),
        "{place:?} {:?}",
        page.regions
    );
}

#[test]
fn pen_and_stamp() {
    let (_, gen::Doc { pdf, .. }) = document();
    let clean = gen::print(&pdf, 0, 600);
    for (seed, kind, blue) in [
        (11, Pen::Blank, true),
        (12, Pen::OverPrint, true),
        (13, Pen::Stamp, false),
    ] {
        let mut rng = Rng::new(seed);
        let mut sheet = clean.clone();
        let place = gen::pen(&mut sheet, 600, kind, blue, &mut rng).expect("room for it");
        let page = gen::compare(&pdf, &gen::capture(&sheet, 600, Capture::Scan, 0, &mut rng));
        let wanted: &[Kind] = match kind {
            Pen::Blank => &[Kind::Added],
            Pen::Stamp => &[Kind::Covered],
            _ => &[Kind::Covered, Kind::Different],
        };
        assert!(
            gen::over(&page.regions, place, wanted),
            "{kind:?}: {:?}",
            page.regions
        );
        if kind == Pen::Blank {
            assert!(
                !gen::has(&page.regions, Kind::Different),
                "{:?}",
                page.regions
            );
        }
    }
}

#[test]
fn another_document_is_foreign_and_pages_are_listed() {
    let (source, gen::Doc { pdf, .. }) = document();
    let other = gen::export(&source.replacen("221/PKS", "222/PKS", 1), "straventa@1.0")
        .expect("it exports")
        .pdf;
    let scan = gen::capture(
        &gen::print(&other, 0, 600),
        600,
        Capture::Scan,
        0,
        &mut Rng::new(7),
    );
    let report = tegas_paper::compare(&pdf, &scan, &Options::default()).expect("readable");
    assert_eq!(report.pages[0].status, Status::Foreign);
    assert_eq!(report.foreign, [1]);
    assert!(report.pages[0].regions.is_empty());
    assert_eq!(
        report.missing,
        (1..=report.reference_pages).collect::<Vec<_>>()
    );
    let code = report.pages[0].code.as_ref().expect("its code was read");
    assert_eq!((code.page, code.hash.len()), (1, 52));
    // Each page of the original, scanned into a PDF: every page is there once.
    let count = gen::page_count(&pdf);
    for p in 0..count {
        let jpeg = gen::capture(
            &gen::print(&pdf, p, 600),
            600,
            Capture::Scan,
            0,
            &mut Rng::new(70 + p as u64),
        );
        let report = tegas_paper::compare(
            &pdf,
            &gen::scan_pdf(&jpeg, 595.0, "", ""),
            &Options::default(),
        )
        .expect("readable");
        let page = &report.pages[0];
        assert_eq!(page.status, Status::Compared, "{:?}", page.dpi);
        assert_eq!(page.page, Some(p as u32 + 1));
        assert!(page.regions.is_empty(), "{:?}", page.regions);
    }
}

#[test]
fn a_scan_pdf_holds_pictures_and_invisible_text_only() {
    let (_, gen::Doc { pdf, .. }) = document();
    let sheet = gen::print(&pdf, 0, 600);
    let jpeg = gen::capture(&sheet, 600, Capture::Scan, 0, &mut Rng::new(71));
    let status = |scan: Vec<u8>| {
        let report = tegas_paper::compare(&pdf, &scan, &Options::default()).expect("readable");
        report.pages[0].status
    };
    let text = "BT /F 12 Tf 100 500 Td (90.000.000) Tj ET";
    assert_eq!(
        status(gen::scan_pdf(&jpeg, 595.0, text, "")),
        Status::NotPictures
    );
    let hidden = "BT 3 Tr /F 12 Tf 100 500 Td (90.000.000) Tj ET";
    assert_eq!(
        status(gen::scan_pdf(&jpeg, 595.0, hidden, "")),
        Status::Compared
    );
    let white = "1 g 100 500 80 20 re f";
    assert_eq!(
        status(gen::scan_pdf(&jpeg, 595.0, white, "")),
        Status::NotPictures
    );
    let note = "/Annots [<< /Type /Annot /Subtype /Square /Rect [100 500 180 520] /IC [1 1 1] >>]";
    assert_eq!(
        status(gen::scan_pdf(&jpeg, 595.0, "", note)),
        Status::NotPictures
    );
    // A page sized in the pixels of the picture, as some tools write it.
    assert_eq!(
        status(gen::scan_pdf(&jpeg, 2480.0, "", "")),
        Status::Compared
    );
    // The resolution is that of the picture, not of the drawing.
    let coarse = gen::capture(&sheet, 600, Capture::Scan120, 0, &mut Rng::new(72));
    let options = Options {
        page: Some(1),
        ..Options::default()
    };
    let report = tegas_paper::compare(&pdf, &gen::scan_pdf(&coarse, 595.0, "", ""), &options)
        .expect("readable");
    assert_eq!(
        report.pages[0].status,
        Status::TooCoarse,
        "{:?}",
        report.pages[0].dpi
    );
}

#[test]
fn a_hostile_pdf_is_refused_before_it_is_read() {
    let (_, gen::Doc { pdf, .. }) = document();
    let refused = |scan: Vec<u8>| {
        let started = std::time::Instant::now();
        let error = tegas_paper::compare(&pdf, &scan, &Options::default())
            .map(|_| ())
            .expect_err("refused");
        assert!(started.elapsed().as_secs() < 5, "{:?}", started.elapsed());
        error
    };
    let catalog = b"<< /Type /Catalog /Pages 2 0 R >>".to_vec();
    let one_page = |extra: Vec<u8>| {
        gen::pdf_of(&[
            catalog.clone(),
            b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
            b"<< /Type /Page /Parent 2 0 R >>".to_vec(),
            extra,
        ])
    };
    let huge = gen::stream(
        "/Type /XObject /Subtype /Image /Width 100000 /Height 100000 /BitsPerComponent 1 \
         /ColorSpace /DeviceGray",
        b"",
    );
    assert!(matches!(refused(one_page(huge)), Error::TooLarge(_)));
    // 40 levels, each naming the next twice.
    let mut tree = vec![catalog.clone()];
    for i in 2..42 {
        let next = i + 1;
        tree.push(format!("<< /Type /Pages /Kids [{next} 0 R {next} 0 R] >>").into_bytes());
    }
    tree.push(b"<< /Type /Page >>".to_vec());
    refused(gen::pdf_of(&tree));
    // The same through two nodes each, so that no array names one twice.
    let mut tree = vec![catalog.clone()];
    for i in 0..40 {
        let (a, b) = (4 + 2 * i, 5 + 2 * i);
        let node = format!("<< /Type /Pages /Kids [{a} 0 R {b} 0 R] >>").into_bytes();
        tree.extend(if i == 0 {
            vec![node]
        } else {
            vec![node.clone(), node]
        });
    }
    refused(gen::pdf_of(&tree));
    // An A0 page as the original: the message names it, not the scan.
    let large = gen::pdf_of(&[
        catalog.clone(),
        b"<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 2384 3370] >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 2384 3370] >>".to_vec(),
    ]);
    let jpeg = gen::capture(
        &gen::print(&pdf, 0, 150),
        150,
        Capture::Scan,
        0,
        &mut Rng::new(73),
    );
    let options = Options {
        page: Some(1),
        ..Options::default()
    };
    assert_eq!(
        tegas_paper::compare(&large, &jpeg, &options).map(|_| ()),
        Err(Error::TooLarge("the original PDF"))
    );
    // 300 MB of zeros in 300 KB.
    let mut bomb = lopdf::Stream::new(lopdf::Dictionary::new(), vec![0; 300 << 20]);
    bomb.compress().expect("compressed");
    let bomb = gen::stream("/Filter /FlateDecode", &bomb.content);
    assert!(matches!(refused(one_page(bomb)), Error::TooLarge(_)));
}

#[test]
fn too_coarse_is_not_checked() {
    let (_, gen::Doc { pdf, .. }) = document();
    let scan = gen::capture(
        &gen::print(&pdf, 0, 600),
        600,
        Capture::Scan120,
        0,
        &mut Rng::new(8),
    );
    let page = gen::compare(&pdf, &scan);
    // Its code may not be readable at all.
    assert!(
        matches!(page.status, Status::TooCoarse | Status::NoPage),
        "{:?}",
        page.status
    );
    let options = Options {
        page: Some(1),
        ..Options::default()
    };
    let report = tegas_paper::compare(&pdf, &scan, &options).expect("readable");
    assert_eq!(report.pages[0].status, Status::TooCoarse);
    assert!(gen::has(&report.pages[0].regions, Kind::Unclear));
}

#[test]
fn a_page_that_cannot_be_matched_has_one_box() {
    let (_, gen::Doc { pdf, .. }) = document();
    let mut sheet = gen::print(&pdf, 0, 600);
    // Strips of 6 mm moved to the side by turns, above the page code: no smooth
    // sheet follows that.
    let (k, row) = (600.0 / 25.4, sheet.w * 3);
    let strip = (6.0 * k) as usize;
    for y in 0..sheet.h - (40.0 * k) as usize {
        if y / strip % 2 == 1 {
            sheet.px[y * row..][..row].rotate_right((2.5 * k) as usize * 3);
        }
    }
    let page = gen::compare(
        &pdf,
        &gen::capture(&sheet, 600, Capture::Scan, 0, &mut Rng::new(14)),
    );
    assert_eq!(page.status, Status::Compared);
    assert_eq!(page.regions.len(), 1, "{:?}", page.regions);
    assert_eq!(page.regions[0].kind, Kind::Unclear);
    assert!(page.regions[0].width > 200.0);
}

#[test]
fn a_page_without_a_code_needs_its_number() {
    let (_, gen::Doc { pdf, .. }) = document();
    let mut sheet = gen::print(&pdf, 0, 600);
    let k = 600.0 / 25.4;
    let start = (sheet.h - (31.0 * k) as usize) * sheet.w * 3;
    sheet.px[start..].fill(255);
    let scan = gen::capture(&sheet, 600, Capture::Scan, 0, &mut Rng::new(9));
    assert_eq!(gen::compare(&pdf, &scan).status, Status::NoPage);
    let options = Options {
        page: Some(1),
        ..Options::default()
    };
    let report = tegas_paper::compare(&pdf, &scan, &options).expect("readable");
    assert_eq!(report.pages[0].status, Status::Compared);
}

#[test]
fn hostile_input_is_refused() {
    let (_, gen::Doc { pdf, .. }) = document();
    let fail = |scan: &[u8]| {
        tegas_paper::compare(&pdf, scan, &Options::default())
            .map(|_| ())
            .expect_err("refused")
    };
    assert_eq!(fail(b"\0\0\0\x18ftypheic"), Error::Heic);
    assert_eq!(fail(b"hello"), Error::UnknownFormat);
    assert!(matches!(fail(b"%PDF-1.7 nothing"), Error::Unreadable(_)));
    assert!(matches!(fail(&[0xff, 0xd8, 0xff, 0]), Error::Unreadable(_)));
    // A PNG that says it is 2 000 000 000 pixels wide and high.
    let mut huge = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    let mut chunk = b"IHDR".to_vec();
    chunk.extend([0x77, 0x35, 0x94, 0, 0x77, 0x35, 0x94, 0, 8, 2, 0, 0, 0]);
    huge.truncate(12);
    huge.extend(&chunk);
    huge.extend(crc(&chunk).to_be_bytes());
    huge.extend(b"\0\0\0\0IDAT\x35\xaf\x06\x1e");
    assert!(matches!(
        fail(&huge),
        Error::TooLarge(_) | Error::Unreadable(_)
    ));
    // Cut and flipped files must not panic.
    let scan = gen::capture(
        &gen::print(&pdf, 0, 150),
        150,
        Capture::Scan120,
        0,
        &mut Rng::new(10),
    );
    let mut rng = Rng::new(20);
    for _ in 0..20 {
        let mut bad = scan.clone();
        let at = rng.below(bad.len());
        bad[at] ^= 0x55;
        bad.truncate(rng.below(bad.len()) + 1);
        let _ = tegas_paper::compare(&pdf, &bad, &Options::default());
    }
}

fn crc(data: &[u8]) -> u32 {
    let mut c = !0u32;
    for &b in data {
        c ^= b as u32;
        for _ in 0..8 {
            c = (c >> 1) ^ (0xedb8_8320 & 0u32.wrapping_sub(c & 1));
        }
    }
    !c
}

#[test]
fn the_payload_is_parsed_strictly() {
    let hash = "A".repeat(52);
    let code = Code::parse(&format!("TEGAS1 2/5 {hash}")).expect("well formed");
    assert_eq!((code.page, code.pages, code.hash), (2, 5, hash.clone()));
    for bad in [
        format!("TEGAS2 2/5 {hash}"),
        format!("TEGAS1 6/5 {hash}"),
        format!("TEGAS1 0/5 {hash}"),
        format!("TEGAS1 +2/5 {hash}"),
        "TEGAS1 2/5 AAAA".into(),
        format!("TEGAS1 2/5 {hash} x"),
    ] {
        assert!(Code::parse(&bad).is_none(), "{bad}");
    }
}

#[test]
fn the_fresh_documents_export() {
    let names = ["fresh", "fresh2"].map(gen::fresh).concat();
    assert!(names.len() >= 8);
    for name in names {
        assert!(
            gen::export(&gen::source(&name), "straventa@1.0").is_some(),
            "{name}"
        );
    }
}

#[test]
fn light_ink_and_lighter_print_on_dark_are_added() {
    let (_, gen::Doc { pdf, .. }) = document();
    let clean = gen::print(&pdf, 0, 600);
    // Light grey, and as pale as pencil, on blank paper.
    for (seed, grey) in [(31, 0xa8), (32, 0xc0)] {
        let mut rng = Rng::new(seed);
        let mut sheet = clean.clone();
        let place = gen::grey_text(&mut sheet, 600, grey, &mut rng).expect("room for it");
        let scan = gen::capture(&sheet, 600, Capture::Scan, 0, &mut rng);
        let page = gen::compare(&pdf, &scan);
        assert!(
            gen::over(&page.regions, place, &[Kind::Added]),
            "grey {grey}: {place:?} {:?}",
            page.regions
        );
    }
}

#[test]
fn white_text_on_a_filled_area_is_added() {
    let source = gen::source("contract-pengadaan-id");
    let (pdf, sheet, place, mut rng) = ["bold@1.0", "report@1.0", "guide@1.0", "form@1.0"]
        .iter()
        .find_map(|theme| {
            let pdf = gen::export(&source, theme)?.pdf;
            let mut rng = Rng::new(33);
            let mut sheet = gen::print(&pdf, 0, 600);
            let place = gen::white_on_dark(&mut sheet, 600, &mut rng)?;
            Some((pdf, sheet, place, rng))
        })
        .expect("a theme with a filled area");
    let scan = gen::capture(&sheet, 600, Capture::Scan, 0, &mut rng);
    let page = gen::compare(&pdf, &scan);
    assert!(
        gen::over(&page.regions, place, &[Kind::Added, Kind::Different]),
        "{place:?} {:?}",
        page.regions
    );
}

#[test]
fn a_change_far_from_the_ink_of_a_long_stroke_is_different() {
    let (source, doc) = document();
    let sheet = gen::print(&doc.pdf, 0, 600);
    let edited = source.replacen("Jalan Contoh 2, Sidoarjo", "Jalan Contoh 7, Sidoarjo", 1);
    let other = gen::forge(&edited, "straventa@1.0", &doc).expect("the edit exports");
    let mut changed = gen::print(&other, 0, 600);
    let place = gen::changed(&sheet, &changed, 600).expect("page 1 changed");
    assert!(place[0] > 39.0, "{place:?}");
    gen::margin_stroke(&mut changed, 600);
    let scan = gen::capture(&changed, 600, Capture::Scan, 0, &mut Rng::new(34));
    let page = gen::compare(&doc.pdf, &scan);
    assert!(
        gen::over(&page.regions, place, &[Kind::Different]),
        "{place:?} {:?}",
        page.regions
    );
}

#[test]
fn a_replaced_code_is_compared_when_none_was_read() {
    let (_, gen::Doc { pdf, .. }) = document();
    let mut sheet = gen::print(&pdf, 0, 600);
    // The code and its quiet zone become a block of print.
    let code = [164.0, 254.0, 192.0, 282.0];
    gen::fill(&mut sheet, 600, code, 255);
    gen::fill(&mut sheet, 600, [170.0, 262.0, 184.0, 272.0], 40);
    let scan = gen::capture(&sheet, 600, Capture::Scan, 0, &mut Rng::new(35));
    let options = Options {
        page: Some(1),
        ..Options::default()
    };
    let report = tegas_paper::compare(&pdf, &scan, &options).expect("readable");
    let page = &report.pages[0];
    assert!(!page.identity_checked && page.edge_mm == 5.0);
    assert!(
        gen::over(&page.regions, code, &[Kind::Different, Kind::Added]),
        "{:?}",
        page.regions
    );
}

#[test]
fn a_blank_side_outside_the_picture_is_unclear() {
    let (_, gen::Doc { pdf, .. }) = document();
    let scan = gen::capture(
        &gen::print(&pdf, 0, 600),
        600,
        Capture::Scan,
        0,
        &mut Rng::new(36),
    );
    assert!(gen::compare(&pdf, &scan).identity_checked);
    let page = gen::compare(&pdf, &gen::crop_left(&scan, 15.0));
    assert!(
        gen::over(&page.regions, [4.0, 60.0, 8.0, 200.0], &[Kind::Unclear]),
        "{:?} {:?}",
        page.status,
        page.regions
    );
}

#[test]
fn several_or_false_codes_and_another_documents_code() {
    let (source, gen::Doc { pdf, .. }) = document();
    let clean = gen::print(&pdf, 0, 600);
    let check = |sheet: &gen::Sheet, page: Option<u32>| {
        let scan = gen::capture(sheet, 600, Capture::Scan, 0, &mut Rng::new(81));
        let options = Options {
            page,
            ..Options::default()
        };
        tegas_paper::compare(&pdf, &scan, &options)
            .expect("readable")
            .pages
            .remove(0)
    };
    let mut decoy = clean.clone();
    gen::qr(&mut decoy, 600, 90.0, 270.0, "TEGASX");
    assert_eq!(check(&decoy, Some(1)).status, Status::BadCode);
    let mut second = clean.clone();
    let hash = "A".repeat(52);
    gen::qr(&mut second, 600, 90.0, 262.0, &format!("TEGAS1 1/2 {hash}"));
    assert_eq!(check(&second, None).status, Status::BadCode);
    // A code of another document, with the page number given by the caller.
    let other = gen::export(&source.replacen("221/PKS", "222/PKS", 1), "straventa@1.0")
        .expect("it exports")
        .pdf;
    assert_eq!(
        check(&gen::print(&other, 0, 600), Some(1)).status,
        Status::Foreign
    );
}

#[test]
fn a_page_full_of_finder_squares_ends_soon() {
    let (_, gen::Doc { pdf, .. }) = document();
    let mut sheet = gen::print(&pdf, 0, 600);
    gen::squares(&mut sheet, 600);
    let scan = gen::capture(&sheet, 600, Capture::Scan, 0, &mut Rng::new(82));
    let started = std::time::Instant::now();
    let page = gen::compare(&pdf, &scan);
    assert_eq!(page.status, Status::NoPage);
    assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
}

#[test]
fn print_moved_up_by_a_line_does_not_match() {
    let (_, gen::Doc { pdf, .. }) = document();
    let mut sheet = gen::print(&pdf, 0, 600);
    // As after a removed line high on the page: everything from 70 mm down to
    // the footer stands 6 mm higher.
    let (k, row) = (600.0 / 25.4, sheet.w * 3);
    let (from, to) = ((150.0 * k) as usize, sheet.h - (40.0 * k) as usize);
    let line = (6.0 * k) as usize;
    sheet
        .px
        .copy_within((from + line) * row..to * row, from * row);
    let page = gen::compare(
        &pdf,
        &gen::capture(&sheet, 600, Capture::Scan, 0, &mut Rng::new(83)),
    );
    assert_eq!(page.status, Status::DoesNotMatch, "{:?}", page.regions);
    assert_eq!(page.regions.len(), 1, "{:?}", page.regions);
    assert_eq!(page.regions[0].kind, Kind::Unclear);
}

/// Its `/W` is an array, which is not the width of a picture. Many scanners and
/// PDF writers make such files.
#[test]
fn a_cross_reference_stream_is_read() {
    let check = |dict: &str| {
        let pdf =
            format!("%PDF-1.7\n1 0 obj<<{dict}/Length 1>>stream\nx\nendstream endobj\n%%EOF\n");
        tegas_paper::check_pdf(pdf.as_bytes(), &Default::default(), "the scan")
    };
    assert_eq!(check("/Type/XRef/W[1 4 2]"), Ok(()));
    // A width given short is still held to the bounds.
    assert!(check("/Type/XRef/W 90000/H 90000/Subtype/Image").is_err());
}
