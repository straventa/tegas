# Paper comparison: what was measured

`tegas-paper` compares a scan or photo of a printed page with its PDF. These
numbers are from made-up paper only. **No real printer, scanner, phone or pen
was used**, so they do not show how well it does on real paper. The real paper
test of the design (section e) is still to be done.

**Out of date.** The numbers below are from before the review fixes on
`ci/paper-fixes`. The report half, `tests/fresh` and `tests/fresh2` have not
been run on the fixed code. Only the tuning half was (at the end of this file).

## How

- **Report half**: 22 samples of `conformance/samples`, each in five themes (110
  pairs, all export). It had been used once before, for the old numbers below.
- **Fresh set**: 8 documents in `crates/tegas-paper/tests/fresh`, written for
  this run and not looked at before the settings were final. 40 pairs.
- The settings were chosen on the other half (the tuning half). Report half and
  fresh set were then each run once.
- The page code and QR are those of the renderer (`page-code: yes`). An edited
  page carries the code of the original, as a forger who copies it would have it.
- "Paper" is drawn by `pdftoppm` at 600 dpi (the program draws with `hayro`),
  then scanned: scale 94 to 100 %, turn up to 1.6 degrees and by quarter turns,
  toner gain, blur, shade, noise, JPEG. "Scan" is 300 dpi and quality 75 to 89.
  "Phone" is 262 dpi and quality 60 to 79, with slant, a slight bend and more
  shade.
- A file that a sample names but does not hold is stood in for by a picture.

    cargo test --release -p tegas-paper --test large -- --ignored --nocapture
    # TEGAS_PAPER_HALF=report TEGAS_PAPER_SIZE=0.85
    # TEGAS_PAPER_HALF=fresh TEGAS_PAPER_SIZE=0.35

## Results

"Marked" means a Different or Covered box over the change. An edit on a page
that was not compared, or was Unclear as a whole, counts as **not marked**.
`≤` is the one-sided 95 % upper bound (Clopper-Pearson). Pages of one document
are alike, so the true uncertainty is wider than these bounds say.

The bars are for text of 9 pt or more.

### 300 dpi scan

| | Report half | Fresh | Bar |
|---|---|---|---|
| Digit, letter, word edits not marked | 0 of 1043 (≤ 0.3 %) | 1 of 394, 0.3 % (≤ 1.2 %) | 0.5 % met |
| Punctuation edits not marked | 0 of 406 (≤ 0.7 %) | 0 of 206 (≤ 1.4 %) | 2 % met |
| Clean pages with a false Different | 2 of 550, 0.4 % (≤ 1.1 %) | 0 of 200 (≤ 1.5 %) | 5 % met |
| Print under pen or stamp not reported | 0 of 165 (≤ 1.8 %) | 0 of 60 (≤ 4.9 %) | 100 % reported, met |
| Signature on blank paper: a Different | 0 of 164 (≤ 1.8 %) | 0 of 60 (≤ 4.9 %) | 2 % met |

### Phone, 262 dpi

| | Report half | Fresh | Bar |
|---|---|---|---|
| Digit, letter, word edits not marked | 28 of 1043, 2.7 % (≤ 3.7 %) | 6 of 394, 1.5 % (≤ 3.0 %) | 2 % **missed** on the report half |
| of these: page Unclear / not compared / compared and missed | 13 / 15 / 0 | 4 / 2 / 0 | |
| Punctuation edits not marked | 9 of 406, 2.2 % (≤ 3.8 %) | 4 of 206, 1.9 % (≤ 4.4 %) | 10 % met |
| Clean pages with a false Different | 2 of 550, 0.4 % (≤ 1.1 %) | 1 of 200, 0.5 % (≤ 2.3 %) | 20 % met |
| Print under pen or stamp not reported | 6 of 164, 3.7 % (≤ 7.1 %) | 1 of 59, 1.7 % (≤ 7.8 %) | 100 % reported, **missed** |
| Signature on blank paper: a Different | 0 of 161 (≤ 1.8 %) | 0 of 59 (≤ 5.0 %) | 5 % met |

4 more pen pages of the report half and 2 of the fresh set were not compared.

### Text under 9 pt, counted apart (no bar)

Not marked, scan and phone: report half 0 of 164 and 2 of 164 (digit, letter,
word), 0 of 25 and 0 of 25 (punctuation); fresh 0 of 65 and 0 of 65, 0 of 13 and
0 of 13.

### Other changes (no bar)

| | Report: scan | Report: phone | Fresh: scan | Fresh: phone |
|---|---|---|---|---|
| Removed line: every changed place marked | 86 of 204 | 82 of 204 | 29 of 76 | 29 of 76 |
| Removed line: some places marked | 16 | 18 | 5 | 5 |
| Removed line: page Unclear as a whole | **102** | **102** | **42** | **40** |
| Swapped names: every place marked | 141 of 155 | 140 of 155 | 61 of 70 | 61 of 70 |
| Swapped names: some / page Unclear | 5 / 8 | 4 / 11 | 3 / 5 | 4 / 5 |
| Added text in the margin not marked | 1 of 200 | 8 of 200 | 1 of 72 | 4 of 72 |

No removed line or swap was passed as unchanged; the few not counted above were
not compared.

### Also

| | Report: scan | Report: phone | Fresh: scan | Fresh: phone |
|---|---|---|---|---|
| Clean pages with a false Added | 0 of 550 | 32 of 550 | 0 of 200 | 8 of 200 |
| Clean pages with an Unclear box | 9 | 58 | 3 | 18 |
| of these Unclear as a whole | 0 | 30 | 0 | 6 |
| Clean pages not compared | 1 | 2 | 0 | 2 |

Another version of the document was accepted by its code 0 times of 110 and of
40 (300 dpi scan).

Comparing a page took 2.1 s at the median and 6.6 s (report) or 5.1 s (fresh) at
the 95th percentile, four at a time on a laptop that was busy with other work.

## Before

The earlier version on the same half: 30 of the 110 pairs did not export, the
test drew its own QR, and an edit counted as not marked only when no box at all
lay over it. So the counts are not the same pages.

| | Scan, old | Scan, new | Phone, old | Phone, new |
|---|---|---|---|---|
| Digit, letter, word edits not marked | 2.0 % | 0.0 % | 2.2 % | 2.7 % |
| Punctuation not called Different | 12.5 % | 0.0 % | 12.8 % | 2.2 % |
| Clean pages with a false Different | 3.0 % | 0.4 % | 13.8 % | 0.4 % |
| Print under pen or stamp not reported | 1.7 % | 0.0 % | 1.7 % | 3.7 % |
| Pen on blank paper: a Different | 2.5 % | 0.0 % | 14 % | 0.0 % |

## What goes wrong

- A removed line moves the lines under it, and half of those pages then match
  too poorly to be judged: Unclear as a whole, with no Different box. A reader
  must not take Unclear for unchanged.
- Some phone pictures are not fitted at all. Such a page is Unclear as a whole
  and has no other box. The numbers above are from before that: then its print
  showed as Added boxes. So there are now fewer false Added on clean phone pages,
  and a pen or stamp on such a page is not reported on its own. It was not
  measured again.

## Not covered

- Edits that move text to another line, other than removed lines.
- A scan inside a PDF is drawn at 3508 pixels on its longer side, so its dpi is
  read as about 300 whatever its pictures hold. The 150 dpi floor applies to PNG
  and JPEG; for a PDF only the blur test guards it.
- Text moved from its neighbours shows as Different; it has no kind of its own.
- The fuzz target `scan` was built, not run, and `cargo deny` was not run. The crate builds for
  wasm32, but was not run there.

## Tuning half after the review fixes (not a result)

39 sample-theme pairs, settings partly tuned on these pages, so it says nothing
about pages that were not looked at. Run before the last two changes (when print
does not match, and Covered for a letter at the edge of a stroke). Scan, phone:

- Digit, letter, word edits not marked: 0 of 328 found pages compared, 3 of 319;
  not compared 5 and 14 of 333.
- Punctuation edits not marked: 1 and 3 of 166.
- Clean pages with a false Different: 0 and 0 of 234. A false "does not match":
  0 and 3 of 234; the rule was then made stricter, and on the logged figures of
  those pages it no longer holds.
- Signature on blank paper with a Different: 2 of 59 and 2 of 58 (**over** the
  2 % bar for scans).
- Print under pen or stamp not reported: 0 of 58, 4 of 56.
- Added grey #A8 and #C0 and a pale pen: all marked on scans; phone 32 of 35, 33
  of 34, 36 of 39. White on dark: 10 of 10, 8 of 10. A side cut off by 15 mm:
  reported 78 of 78. A change far from a long pen line: Different 14 and 13 of 15.
- Another version: rejected by its code 39 of 39.
- A compare took 3.6 s at the median and 7.7 s at the 95th percentile, on a
  machine with a load of 20 or more.

The faintest ink found by design is about 35 levels of 255 from the level around
it, on an even place at least 0.5 mm from any print; nearer print only dark ink
and the tile comparison see it.
