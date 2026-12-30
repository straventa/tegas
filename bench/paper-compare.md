# Paper comparison: what was measured

`tegas-paper` compares a scan or photo of a printed page with its PDF. These
numbers are from made-up paper only. **No real printer, scanner, phone or pen
was used**, so they do not show how well it does on real paper. The real paper
test of the design (section e) is still to be done.

## How

- The documents are the made-up samples in `conformance/samples`, each in five
  themes, with the bottom margin raised to 32 mm and a page code added by the
  test (`crates/tegas-paper/tests/gen`). The page code of the renderer itself
  was not used.
- "Paper" is drawn by `pdftoppm` at 600 dpi (the program draws with `hayro`),
  then scanned: scale 94 to 100 %, turn up to 1.6 degrees and by quarter turns,
  toner gain, blur, shade, noise, JPEG. "Scan" is 300 dpi and quality 75 to 89.
  "Phone" is 262 dpi and quality 60 to 79, with slant, a slight bend and more
  shade.
- Edits are made in the source and exported again, with the page code of the
  original copied onto the page. Only edits that stay on their line count.
  Up to six are put on one page.
- The samples were split in two by document. Every setting was chosen on one
  half. The table is the other half (22 samples), run once with those settings:
  2376 pages, 47 minutes on 4 cores of a laptop that was busy with other work.
- 30 of the 110 sample and theme pairs do not export and were left out, so the
  counts are under the ones planned: 879 letter, digit and word edits (1000
  wanted), 304 punctuation edits (500) and 400 clean pages (500), each under
  both conditions.

    cargo test --release -p tegas-paper --test large -- --ignored --nocapture
    # TEGAS_PAPER_HALF=report TEGAS_PAPER_SIZE=0.85

## Results

"Marked" means a Different or Covered box over the change.

| | 300 dpi scan | Bar | Phone | Bar |
|---|---|---|---|---|
| Digit, letter, word edits not marked at all | 18 of 879 (2.0 %) | 0.5 % **missed** | 19 of 879 (2.2 %) | 2 % **missed** |
| of these: digits | 5 of 245 | | 5 of 245 | |
| letters | 13 of 320 (4.1 %) | | 14 of 320 (4.4 %) | |
| words | 0 of 314 | | 0 of 314 | |
| Punctuation edits not marked at all | 1 of 304 (0.3 %) | 2 % met | 4 of 304 (1.3 %) | 10 % met |
| Punctuation edits marked only as Added, not Different | 37 of 304 (12 %) | | 35 of 304 (12 %) | |
| Punctuation edits not called Different, both together | 38 of 304 (12.5 %) | 2 % **missed** if the label counts | 39 of 304 (12.8 %) | 10 % **missed** if the label counts |
| Clean pages with a false Different | 12 of 400 (3.0 %) | 5 % met | 55 of 400 (13.8 %) | 20 % met |
| Clean pages with a false Added | 0 of 400 | | 20 of 400 (5 %) | |
| Clean pages with an Unclear box | 8 of 400 | | 22 of 400 | |
| Print under pen or stamp: Covered or Different | 118 of 120 (98.3 %) | 100 % **missed** | 118 of 120 (98.3 %) | 100 % **missed** |
| Signature on blank paper: a Different on the page | 3 of 119 (2.5 %) | 2 % **missed** | 17 of 119 (14 %) | 5 % **missed** |
| Signature on blank paper: marked Added | 117 of 119 | | 117 of 119 | |
| Another version of the document accepted by its code | 0 of 80 | 0 met | (not run) | |

Comparing a page took 1.8 s at the median and 7.3 s at the 95th percentile,
on the busy laptop, four at a time.

## What goes wrong

- Single letters that look alike (`c` and `e`, `i` and `l`) are the most
  missed edits.
- A comma added after a word is often called Added, not Different.
- On phone pictures, a clean page gets a false Different about one time in
  seven, most often in `technical@1.0` (19 of the 55) and `large-print@1.0`
  (10).
- A page with little text is the worst case: there is little to fit it by, and
  the whole text can be marked Different. A page number far from other print is
  marked for the same reason.
- A black stroke over white letters on a dark bar adds no visible ink.

## Not covered

- Removed lines, swapped names and added margin text are not in the large set.
- Edits that move text to another line are not in it either (they are easier).
- Text under 9 pt is not counted apart.
- A scan inside a PDF is drawn at 3508 pixels on its longer side, so its dpi is
  read as about 300 whatever its pictures hold. The 150 dpi floor applies to PNG
  and JPEG; for a PDF only the blur test guards it.
- Text moved more than 0.5 mm from its neighbours shows as Different; it has no
  kind of its own.
- No wasm build, no fuzz target yet, and `cargo deny` was not run (the licences
  of the new crates, read from their manifests, are on the list in `deny.toml`).
