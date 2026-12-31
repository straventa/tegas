# Paper comparison: what was measured

`tegas-paper` compares a scan or photo of a printed page with its PDF. These
numbers are from made-up paper only. **No real printer, scanner, phone or pen
was used**, so they do not show how well it does on real paper. The real paper
test of the design (section e) is still to be done.

In short: of 1831 changed letters, digits and words, on a scan and again on a
phone photo, **none was passed without a warning**. But 15 of them on scans and 79
on phone photos lay on pages that the check could not compare or called unclear
as a whole. Then a person has to look. That misses two bars below.

## How

- **Report half**: 22 samples of `conformance/samples`, each in five themes (110
  pairs, all export). It was used twice before, for older versions of the code.
- **Fresh** and **Fresh 2**: 8 documents each, in `crates/tegas-paper/tests/fresh`
  and `fresh2`. 40 pairs each. Fresh was used once before. Fresh 2 was written
  after the last review of the method and looked at by nobody before this run.
- The settings were chosen on the other half (the tuning half). Then each set was
  run once, on commit `b700e7b`. The later commits change which PDF, PNG and JPEG
  files are accepted, and take the lower resolution when the two sides differ by
  more than 10 %. Fresh 2 was run again on `91cc513`, and every number was the
  same.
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
    # TEGAS_PAPER_HALF=fresh TEGAS_PAPER_SIZE=0.35, and the same for fresh2

## Results

"Marked" means a Different or Covered box over the change. An edit on a page
that was not compared, or was Unclear as a whole, counts as **not marked**.
`≤` is the one-sided 95 % upper bound (Clopper-Pearson). Pages of one document
are alike, so the true uncertainty is wider than these bounds say.

The bars are for text of 9 pt or more.

### 300 dpi scan

| | Report half | Fresh | Fresh 2 | Bar |
|---|---|---|---|---|
| Digit, letter, word edits not marked | 12 of 1044, 1.1 % (≤ 1.9 %) | 3 of 395, 0.8 % (≤ 2.0 %) | 0 of 392 (≤ 0.8 %) | 0.5 % **missed** |
| of these: page not compared / missed without a warning | 12 / 0 | 3 / 0 | 0 / 0 | |
| Punctuation edits not marked | 6 of 405, 1.5 % (≤ 2.9 %) | 2 of 205, 1.0 % (≤ 3.0 %) | 2 of 167, 1.2 % (≤ 3.7 %) | 2 % met |
| of these: page not compared / missed without a warning | 6 / 0 | 2 / 0 | 1 / 1 | |
| Clean pages with a false Different | 2 of 550, 0.4 % (≤ 1.1 %) | 0 of 200 (≤ 1.5 %) | 0 of 200 (≤ 1.5 %) | 5 % met |
| Print under pen or stamp not reported | 0 of 165 (≤ 1.8 %) | 0 of 60 (≤ 4.9 %) | 0 of 60 (≤ 4.9 %) | 100 % reported, met |
| Signature on blank paper: a Different | 0 of 163 (≤ 1.8 %) | 1 of 60, 1.7 % (≤ 7.7 %) | 1 of 58, 1.7 % (≤ 7.9 %) | 2 % met |

### Phone, 262 dpi

| | Report half | Fresh | Fresh 2 | Bar |
|---|---|---|---|---|
| Digit, letter, word edits not marked | 47 of 1044, 4.5 % (≤ 5.7 %) | 15 of 395, 3.8 % (≤ 5.8 %) | 17 of 392, 4.3 % (≤ 6.4 %) | 2 % **missed** |
| of these: page not compared / Unclear / missed without a warning | 34 / 13 / 0 | 11 / 4 / 0 | 17 / 0 / 0 | |
| Punctuation edits not marked | 12 of 405, 3.0 % (≤ 4.8 %) | 9 of 205, 4.4 % (≤ 7.5 %) | 9 of 167, 5.4 % (≤ 9.2 %) | 10 % met |
| of these: page not compared / Unclear / missed without a warning | 9 / 2 / 1 | 6 / 1 / 2 | 7 / 0 / 2 | |
| Clean pages with a false Different | 2 of 550, 0.4 % (≤ 1.1 %) | 1 of 200, 0.5 % (≤ 2.3 %) | 0 of 200 (≤ 1.5 %) | 20 % met |
| Print under pen or stamp not reported | 16 of 163, 9.8 % (≤ 14.5 %) | 3 of 59, 5.1 % (≤ 12.6 %) | 2 of 57, 3.5 % (≤ 10.6 %) | 100 % reported, **missed** |
| Signature on blank paper: a Different | 1 of 160, 0.6 % (≤ 2.9 %) | 3 of 59, 5.1 % (≤ 12.6 %) | 1 of 58, 1.7 % (≤ 7.9 %) | 5 % met, but **missed** on Fresh |

Pen pages that were not compared are not in the pen rows: 1, 0 and 1 on scans, 6,
2 and 4 on phone photos. Of the 21 phone pages where print under a pen or stamp
was not reported, the four that we looked at were pages with little print, called
Unclear as a whole.

### Text under 9 pt, counted apart (no bar)

Not marked, for the three sets in order. Digit, letter, word: scan 4 of 165, 0 of
64, 0 of 69; phone 3 of 165, 0 of 64, 1 of 69, all on pages that were not
compared. Punctuation: 0 of 24, 0 of 13, 0 of 14 on both.

### Other changes (no bar)

| | Report: scan | Report: phone | Fresh: scan | Fresh: phone | Fresh 2: scan | Fresh 2: phone |
|---|---|---|---|---|---|---|
| Removed line: every changed place marked | 82 of 204 | 79 of 204 | 30 of 76 | 29 of 76 | 29 of 76 | 29 of 76 |
| some places marked | 17 | 17 | 4 | 5 | 1 | 1 |
| "does not match" | 30 | 21 | 22 | 19 | 17 | 13 |
| page Unclear as a whole | **74** | **82** | **19** | **19** | **27** | **27** |
| only another mark / not compared | 1 / 0 | 1 / 4 | 0 / 1 | 0 / 4 | 1 / 1 | 1 / 5 |
| Swapped names: every place marked | 142 of 155 | 138 of 155 | 60 of 70 | 59 of 70 | 64 of 70 | 61 of 70 |
| some / does not match / Unclear / not compared | 4 / 2 / 6 / 1 | 4 / 2 / 8 / 3 | 3 / 1 / 5 / 1 | 4 / 1 / 4 / 2 | 4 / 0 / 1 / 1 | 4 / 0 / 3 / 2 |
| Added text in the margin not marked | 2 of 200 | 13 of 200 | 0 of 72 | 3 of 72 | 1 of 72 | 3 of 72 |
| of these without a warning at the place | 0 | 6 | 0 | 1 | 1 | 1 |
| Added grey text #A8 marked | 100 of 100 | 98 of 100 | 35 of 36 | 36 of 36 | 36 of 36 | 32 of 36 |
| Added grey text #C0 marked | 99 of 100 | 92 of 100 | 35 of 36 | 36 of 36 | 36 of 36 | 33 of 36 |
| Added pale pen marked | 110 of 110 | 105 of 110 | 39 of 40 | 39 of 40 | 38 of 40 | 39 of 40 |
| Added white on dark marked | 35 of 35 | 35 of 35 | 12 of 12 | 12 of 12 | 13 of 13 | 13 of 13 |

No removed line or swap was passed as unchanged.

### Also

| | Report: scan | Report: phone | Fresh: scan | Fresh: phone | Fresh 2: scan | Fresh 2: phone |
|---|---|---|---|---|---|---|
| Clean pages with a false Added | 5 of 550 | 12 of 550 | 0 of 200 | 4 of 200 | 1 of 200 | 6 of 200 |
| Clean pages with an Unclear box | 9 | 89 | 3 | 30 | 3 | 28 |
| of these Unclear as a whole | 0 | 30 | 0 | 6 | 0 | 0 |
| Clean pages called "does not match" | 0 | 1 | 0 | 0 | 0 | 0 |
| Clean pages not compared | 3 | 17 | 0 | 7 | 0 | 8 |

Another version of the document was rejected by its code 190 of 190 times (300
dpi scan). A side cut off by 15 mm was reported 380 of 380 times.

Comparing a page took 2.4 s (report) and 3.3 s (Fresh 2) at the median, 3.0 s and
5.9 s at the 95th percentile, four at a time on a laptop that was busy with other
work.

## What goes wrong

- A removed line moves the lines under it, and about a third of those pages then
  match too poorly to be judged: Unclear as a whole, with no Different box. A reader
  must not take Unclear for unchanged.
- Some phone pictures are not fitted at all, mostly of pages with little print.
  Such a page is Unclear as a whole and has no other box, so a pen or stamp on it
  is not reported on its own.
- Some pages, most of them phone photos, are not compared at all. We did not look
  into each cause. A person has to look at them.

## Not covered

- Edits that move text to another line, other than removed lines.
- A scan PDF must be one picture on each page. Its dpi is that of the placed
  picture, so the dpi floors apply to it as to PNG and JPEG. The tables above
  were not measured with scan PDFs.
- Text moved from its neighbours shows as Different; it has no kind of its own.
- The fuzz target `scan` had only a short trial run.
- The numbers are from the program, not from the web page, which runs the same code.

## Faint ink

The faintest ink found by design is about 35 levels of 255 from the level around
it, on an even place at least 0.5 mm from any print; nearer print only dark ink
and the tile comparison see it.
