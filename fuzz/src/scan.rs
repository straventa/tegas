//! The reader of scans of `tegas compare`. A scan comes from anyone.

use tegas_paper::{compare, Limits, Options};

/// A small page with some print on it, to compare with.
pub const PAGE: &[u8] = b"%PDF-1.7\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 200]/Contents 4 0 R>>endobj\n4 0 obj<</Length 48>>stream\n20 20 60 8 re 90 90 40 4 re 120 150 50 20 re f\nendstream endobj\ntrailer<</Root 1 0 R>>\n%%EOF\n";

/// A scan PDF as it is read: one fax picture of white lines, and invisible text.
pub const SCAN: &[u8] = b"%PDF-1.7\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 200]/Contents 4 0 R/Resources<</XObject<</P 5 0 R>>>>>>endobj\n4 0 obj<</Length 55>>stream\nq 200 0 0 200 0 0 cm /P Do Q BT 3 Tr /F 9 Tf (x) Tj ET\nendstream endobj\n5 0 obj<</Subtype/Image/Width 200/Height 200/ColorSpace/DeviceGray/BitsPerComponent 1/Filter/CCITTFaxDecode/DecodeParms<</K -1/Columns 200/Rows 200>>/Length 25>>stream\n\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\nendstream endobj\ntrailer<</Root 1 0 R>>\n%%EOF\n";

/// The first byte says whether the page number is given. The rest is a scan.
pub fn scan(data: &[u8]) {
    let Some((&first, scan)) = data.split_first() else {
        return;
    };
    let options = Options {
        limits: Limits {
            max_bytes: 1 << 20,
            max_pages: 3,
            max_pixels: 16_000_000,
        },
        page: (first & 1 == 1).then_some(1),
        only: None,
    };
    let _ = compare(PAGE, scan, &options);
}
