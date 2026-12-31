# Page code and paper comparison

**Load-bearing point.** A code or QR never proves that a paper is unaltered, because a forger copies it along with the page. Layer 1 answers "which document, which page". Only layer 2, the comparison, answers "does it say the same". The guide must say this.

**Evidence labels.** [repo] = read in the code. [crates.io] = checked today. [sim] = my own small simulation. [unverified] = not checked.

## (a) Recommended design

**Front matter:** `page-code: yes`. Any other value is T1502; no key means no code. It follows the `contents` rule: if a profile declares `page-code` in `fields`, it stays an ordinary field. The key is not shown among the facts. Only the PDF prints the code; TARGETS.md says the other exports leave it out.

**What is hashed** (SHA-256, with `frame` from SEAL 4.4):
```
code = SHA-256(frame("tegas-page-code-v1", H(source), profile-id, H(profile), theme-id, H(theme),
                     name1, H(file1), name2, H(file2), ...))      H = SHA-256, 32 raw bytes
```
- `source` is the standard form (the output of `fmt`). A sealed `document.tegas` is already in it.
- Files are only those in `document.referenced_files()`, sorted by name bytes. An unsealed reader cannot know about unused attachments (S4015).
- Not included: PDF hash (circular), signers, document version, engine version. The statement already binds the PDF, which holds the code.
- From a `.tegasx`: use the files inside. From a `.tegas`: use the same profile, theme and files that `export pdf` loads. A missing file means no code.

**Printed line** in the footer: existing title (cut if long), `2/5`, and `7K3M-9QXA-02TD-WZ5H`. That is the first 16 characters (80 bits) of the hash in Crockford base32, which has no I, L, O or U. The full title and any number stay on page 1.

**QR payload** (ASCII, QR alphanumeric mode): `TEGAS1 2/5 <52 base32 characters>`
- 52 characters hold all 256 bits, and the first 16 are the printed code, so a person can compare by eye.
- Longest case: 6+1+7+1+52 = 67 characters, the capacity of version 4 level Q [from memory; assert in a test]. More than 999 pages gives `DoesNotFit`.
- Fixed version 4, level Q, fixed mask. 33 modules of 0.5 mm = 16.5 mm, or 20.5 mm with the quiet zone. Always black on a white box.
- No URL and no title in it.

**Module size, measured 2026-12-30** [sim]. 0.5, 0.6 and 0.7 mm on the pages of one made-up document in the 11 themes on A4 and A5, drawn at 600 dpi, then 97 % scale, 1.5 degrees, blur, toner gain, shade, noise and JPEG 60. One run of each page. Read with `rqrr` 0.11.0; more pages at the larger sizes because the margin is larger.

| Pages read | 0.5 mm, margin 32 mm | 0.6 mm, margin 36 mm | 0.7 mm, margin 40 mm |
|---|---|---|---|
| 150 dpi, one look at the whole page | 0 of 148 | 52 of 152 | 125 of 155 |
| 200 dpi, one look at the whole page | 72 of 148 | 128 of 152 | 146 of 155 |
| 150 and 200 dpi, with retries | all 148 | all 152 | all 155 |

The retries are: the bottom right corner (60, 45 and 75 mm square), enlarged 1 to 3 times, as it is, blurred and cut at three thresholds. With them the smallest size is read on every page, so it is **0.5 mm**. The comparison (layer 2) must read this way; one look at the whole page is not enough. Real paper and phones are not measured.

**Drawing.** One Typst `curve` with all modules as sub-paths, so there are no seams. With the opt-in, the bottom margin becomes `max(theme, 32 mm)`. Themes have 16 to 30 mm today [repo], so opted-in documents reflow. Page totals need two layout passes: count, then fill. Fail if the count changes.

**Command:** `tegas compare SCAN... --with FILE.tegasx|FILE.pdf [--page N] -o DIR`. It writes marked PNGs and a JSON report.

| Exit | Meaning |
|---|---|
| 0 | every page compared, no difference found |
| 1 | print differs or does not match, or the page names another document |
| 3 | a person must look: added ink, covered text, unclear area, missing page, a page code that is false or not the only one, a scan PDF page that is not one picture alone |
| 2 | could not run |

A normal signed paper gives 3. Fixed closing sentence: "This compares pictures. It does not say that the paper or the signatures are genuine. A person decides." Before it stands: the answer covers only the pictures in the report; keep and use those, not the scan PDF.

**Web:** a third page, `paper.html`, using the same Rust code. The signing page draws with pdf.js [repo], but the comparison must not, or web and command could disagree.

**New crate `tegas-paper`** (no files, no network):

| Need | Choice | State |
|---|---|---|
| Write QR | `qrcodegen` =1.8.0, MIT, no dependencies (last release 2022) | [crates.io] |
| Read QR | `rqrr` 0.11.0, (MIT OR Apache-2.0) AND ISC, needs `g2p` and `lru`, `image` off | [crates.io]; wasm build and `g2p` licence [unverified] |
| Draw PDF pages, also scanned PDFs | `hayro` =0.7.1, Apache-2.0 OR MIT, already in Cargo.lock through typst-svg | [repo]; quality on scans [unverified] |
| PNG, JPEG | `png`, `zune-jpeg`, already in the lock | [repo] |
| Alignment | own code, about 400 lines; `imageproc` is not needed | |

HEIC is refused with a clear message.

## (b) Comparison, step by step

1. **Reference.** For a `.tegasx`, run `verify` first and show its result above everything. Broken contents stop the run. With an older engine (S3007), use the stored PDF and say it was not checked against its source. For a plain PDF, say that nothing vouches for it.
2. **Draw** the reference at 300 dpi with `hayro`.
3. **Read the scan.** Take dpi from the fitted page, not from file metadata. Under 150: not checked. 150 to 250: compared, with "small marks can be missed". 250 and up: full check.
4. **Find the page by QR** in any rotation. Full hash differs: "this page names another document or version", no comparison. No QR: `--page N` is needed, and only flat scans work. All QR codes of the page are gathered: two that differ, or a `TEGAS` code that is not valid, stop the comparison. If the scan or the original has no readable code, the result says that the identity was not checked. A readable code of another document is refused even when the page number is given.
5. **Coarse fit.** Homography from the QR corners, refined on printed blocks across the page (robust fit).
6. **Local fit.** 12 mm blocks, half over each other, normalised correlation, then one smooth sheet through the offsets that agree. A block far off the sheet stops counting, so that a shifted line is not followed and hidden. There is no "moved" kind: what the sheet does not explain shows as a difference.
7. **Ink maps.** Divide the scan by its local paper brightness, which removes shadow. Threshold the reference as a printer would. This matters: without it, clean pages scored as high as a 3 changed to 8 [sim].
8. **Two comparisons.**
   - *Added*: ink on the scan where the original has none within 1 pixel, summed in a 1.5 mm window, reported from 0.035 mm².
   - *Print*: tile by tile. Each tile of 20 px is moved to where its print fits, never far from its neighbours. The original, blurred like the scan, is taken from it. Where what is left over, measured against the local contrast, is over 0.40, the print differs, whether it is gone or new.
9. **Sort each region.** Where the page cannot be matched, nothing on it is called anything: **if under 75 % of the tiles of a page correlate above 0.8, the page is Unclear as a whole and has no other boxes.**

| Region | Report |
|---|---|
| print that differs from the fitted original | **Different**, also if made by pen |
| the same, inside or touching a stamp or pen group (large or coloured added ink) | **Covered, not checked** |
| added, clear of print (margin, blank field, signature box) | **Added** |
| added, touches print, larger than about 2 line heights or coloured | **Added**, and the print under it is **Covered, not checked** |
| little contrast or sharpness | **Unclear, not checked** |

Colour only helps; black pen is separated by size and shape. If in doubt, choose Different, except on a page that is Unclear as a whole. Boxes of one kind that touch or overlap are one box.

10. **Across pages:** order does not matter. List missing, repeated and foreign pages. The QR modules are left out only if the same payload was read from the scan at that place; the quiet zone is compared as blank paper.

**What "nothing found" may mean.** Only that every part of the sheet was looked at, or that the parts that were not are named:
- The outer 4 mm is not compared, and print is compared only from 5 mm in. Every report names this.
- A part of the sheet outside the picture, wider than 2 mm beyond that edge, is Unclear, also where the original is blank.
- Where the original is one even tone (paper or a filled area), at least 0.5 mm from any edge of it, the scan must be that tone too: light ink on paper and lighter print on dark areas are Added.
- Print is Covered only where added pen or stamp ink lies within 1 mm of the pixels that differ.
- A page under 75 % of matching tiles has the status "does not match" (exit 1) only when all of these hold: it was scanned at about 250 dpi or more (248 as measured); it can be cut across so that each part holds at least 10 % of the tiles, at least 98 % of the tiles above the cut fit and at most 40 % of those under it; and at least 60 % of the failing tiles are dark and sharp. Every other such page, such as a 200 dpi scan with a removed line, or a line removed near the top, stays Unclear as a whole (exit 3).

**Hostile input.** Before `hayro` reads a PDF, every object in it is checked: page tree size, declared picture sizes, decoded stream sizes, nesting, inline pictures. What could be read two ways is refused, and so is JPEG 2000. A scan PDF is a small strict format, read by our own reader: each page is one picture (JPEG, Flate or fax), upright or turned by quarters, with at most invisible text; the catalog has no form, layers or script. The rest of the page counts as outside the picture. A report covers only its own pictures, because another reader may show a crafted file differently. The dpi floors apply to the resolution of the placed picture. The QR search counts finder squares first and has a fixed budget. Known and open: a cross-reference that names another object than the header of its object stream does can mislead the size checks. We found no way that this gives a wrong answer, but it can use up time or memory.

**Measured** [sim]: one contract page set, 11 edits, simulated print, scan and phone. Unit: mm² of differing ink.

| | Highest score on clean pages | Lowest score of an edit |
|---|---|---|
| 200 dpi | 0.078 | 0.105 (period to comma) |
| 300 dpi | 0.036 | 0.119 (period removed) |

- 3 to 8 scored about 0.20 at 300 dpi. So work at 300 dpi, with a starting threshold of 0.07 mm².
- Limits of this test: 6 clean pages per setting, 1 run per edit, coarse position assumed known within 2 px, same PDF renderer on both sides, no pen, no real paper. It shows feasibility, not accuracy.
- Need measured evidence: the 0.07 threshold, the dpi floors, 0.5 mm, 2 line heights, the unclear limits, and all text under 8 pt (at 6 pt an edit has about a third of the ink).

## (c) Attacks and limits

| Case | Layer 1 | Layer 2 |
|---|---|---|
| Text changed, code copied | misses | catches, within the limits above |
| Page from another version | QR hash differs | not needed |
| Page swapped or removed | page number | lists it |
| Change hidden under a stamp or signature | misses | "Covered, not checked" |
| Change by pen, 3 made into 8 | misses | Different |
| Stranger grinds a document for the same printed code | about 2^80 work | full hash in the QR |
| **Author** makes two documents with one printed code | about **2^40, feasible** | 2^128 for the full hash; `verify` shows which one was sealed |
| Fake `.tegasx` handed over with a matching paper | misses | misses; only confirmed logins in `verify` help |
| Copied or forged pen signature | misses | misses |
| Comma, or text under 8 pt, on a poor scan | misses | may miss; the report says so |
| Bent or shadowed photo | – | Unclear where the local fit fails |

Privacy: the hash lets someone who knows all but a small part of a document test guesses for the rest, such as one amount. The guide should say so.

## (d) Compatibility

- **Why it holds:** key `page-code` gives T2012 in engines 0.2.0 and 0.3.0 unless a profile declares it, and then it stays an ordinary field. So no document they could seal changes meaning.
- `d.code` exists only with the opt-in, as `contents` does today. Every template change sits behind `if "code" in d`, including the margin.
- `SAME_BYTES` is a promise per engine version, not per document. Set it to `["0.2.0", "0.3.0"]`, add `"0.4.0"` to `RELEASED`, raise `LAYOUT` to 10, bless `layout.txt`, and update SEAL 12.1, stability.md and the pinned tests.
- **Freeze first.** `engine-0.2.0.sha256` covers only what 0.2.0 could print (38 samples x 11 themes + 6). Add `engine-0.3.0.sha256`, made from the tagged 0.3.0 code, with contents, notes, pen columns, signature blocks and a profile that owns a `page-code` field, in all 11 themes. Never bless it.
- **Watch out:** the working tree has uncommitted changes to `template.typ`, `pdf.rs` and `layout.txt`, still at LAYOUT 9, after the commit "Version 0.4.0". There is no `engine-0.3.0` tag yet. Freeze only after those land and the tag is pushed.
- Tegas 0.4.0 will report an opted-in file as failed (S3001) as well as newer (S3007). It cannot be fixed backwards; put it in the release notes.
- `hayro` must keep default features off, so feature merging cannot touch Typst. The frozen tests guard this.

## (e) Test plan

**Generator** (test-only Rust, seeded): draw at 600 dpi, toner gain and edge noise, scale 94 to 100 %, rotation, perspective, bend, blur, shadow, noise, JPEG. Pen strokes, initials and stamps in blue and black, on blank space and over text. Edits are made in the source and exported again: digit, letter, sign, punctuation, word, swapped names, removed line, added margin text. Draw the "paper" with a second renderer (`pdftoppm`), or the test flatters itself.

| Bar, text of 9 pt or more | 300 dpi scan | phone, 250 dpi or more |
|---|---|---|
| Missed digit, letter or word edits (1000 or more) | 0.5 % or less | 2 % or less |
| Missed punctuation edits (500 or more) | 2 % or less | 10 % or less |
| False "Different" on clean pages (500 or more) | 1 per 20 pages or less | 1 per 5 pages or less |
| Print under pen reported as covered or different | 100 % | 100 % |
| Pen on blank space called "Different" | 2 % of pages or less | 5 % or less |
| Wrong page or document accepted by QR | 0 | 0 |

- Tune on one half of the documents and report the other half.
- **Real paper gate:** 20 pages, 2 printers, 1 scanner, 2 phones, half of them edited, all signed by pen. Publish the numbers, also bad ones.
- Also: QR read back from every theme and page size, native and wasm give the same JSON, a fuzz target for scan input, limits on pixels and pages.

## (f) Work packages, in order, each under a day

| # | Work | Owned files |
|---|---|---|
| 1 | Tag, then freeze engine 0.3.0 | `crates/tegas-cli/src/frozen_tests.rs`, `tests/golden/engine-0.3.0.sha256` |
| 2 | Spec: key, hash, payload, test vectors | `spec/SPEC.md`, `SEAL.md`, `TARGETS.md`, `conformance/` |
| 3 | Key in the core, hash function | `crates/tegas-core/src/{check,profile}.rs`, new `page_code.rs` |
| 4 | QR, footer, two passes; callers pass the hash in `Stamp` | `crates/tegas-render/src/{pdf,model,lib}.rs`, `template.typ`, `engine.rs`; callers in cli, api, wasm |
| 5 | Exports leave the key out; editor and starters | `crates/tegas-office`, `html.rs`, `latex.rs`, `web/src/editor.ts` |
| 6 | **Spike, go or stop:** `hayro` and `rqrr` in wasm, size at most 3 MB gzip, real scans | scratch only |
| 7 | Generator and scoring | `crates/tegas-paper/tests/` |
| 8 | Read input, find page, coarse fit | `crates/tegas-paper/src/{input,page,fit}.rs` |
| 9 | Local fit, ink maps, regions | `crates/tegas-paper/src/{local,ink,regions}.rs` |
| 10 | Tune against (e), write the results | `crates/tegas-paper`, `bench/` |
| 11 | Command and report | `crates/tegas-cli/src/commands/compare.rs`, `main.rs` |
| 12 | Web page, third wasm module | `crates/tegas-wasm/src/paper.rs`, `web/paper.html`, `web/src/paper.ts`, `web/scripts/build-wasm.sh`, `web/vite.config.ts` |
| 13 | Fuzz target, guide, stability page | `fuzz/`, `docs/guides/paper-and-digital-signing.md`, `docs/stability.md` |

1 to 5 can ship alone. 6 can run beside them.

Left out on purpose: OCR, PDF text comparison, photos without a QR, HEIC, per-page hashes, a signature inside the QR, storing the scan in the sealed file.

## (g) Decisions for the owner

1. **May the comparison ship before the real paper test passes?** Recommendation: ship the page code in 0.5.0, and the comparison labelled "preview" with its measured numbers. Drop the label only after the gate in (e).
2. **Should the starters for handover, acceptance and contract include `page-code: yes`?** Recommendation: yes. The line is visible and easy to delete, existing documents do not change, and photos cannot be checked without the QR.
3. **May the QR leave out the title or number?** This departs from "the same facts". Recommendation: yes. The title is printed beside it and bound by the hash, the QR stays small, and a photo of one corner does not reveal what the document is.

