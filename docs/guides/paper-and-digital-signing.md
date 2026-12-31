# Sign on paper and by login

One record can be signed with a pen, with a login, or both. You write it once. All names are made up.

**Signatures are previews. Do not use them for real sign-offs.** A box for a pen is not a signature to Tegas: nothing reads it or checks it.

## 1. Start the record

```sh
tegas new handover -o handover.tegas
tegas check handover.tegas
```

```text
handover.tegas: 0 format errors. Facts, names and legal terms were not checked. 0 warnings.
```

The signers table has a column of the type `handwritten`:

```tegas
| Name {text}  | Organisation {text}  | Role {enum:signer-role} | Signature {handwritten} |
|--------------|----------------------|-------------------------|-------------------------|
| Kai Sample   | Sample Office Supply | handed-over-by          |                         |
| Omar Example | Example City Library | received-by             |                         |
```

Leave its cells blank. Any text there is an error. `acceptance-record@1.0` also has a blank `date` column, for the day that each person signs.

## 2. Sign on paper

```sh
tegas export pdf handover.tegas -o handover.pdf
tegas export docx handover.tegas -o handover.docx
```

Print the PDF. The signers stand beside each other, each with a name, a role and room to sign. Word shows the same blocks. The style of the paper gives them their look: `theme: form@1.0` draws a form with lines on all sides, and `theme: paper@1.0` a line to sign on.

## 3. Sign by login

A login signature needs the email of each signer and a login that you have set up. See [Sign a contract](contract-signatures.md).

```sh skip
tegas seal handover.tegas --author 'Kai <kai@supply.example>' \
  --signer 'Omar <omar@library.example>' -o handover.tegasx
tegas sign handover.tegasx --as omar@library.example -o signed.tegasx
tegas finalize signed.tegasx -o final.pdf
```

## 4. Keep both as one record

To use pen and login for one record, seal first. Then print `final.pdf`, or `document.pdf` from inside the sealed file, and sign that paper. Its pages before the signature page are the pages that the login signers saw.

- A scan of the signed paper is not part of the sealed file. `verify` says nothing about it. Keep the scan beside the sealed file.
- Do not add a scan or a date to the source after sealing. That makes another document, and the login signatures do not cover it.

## 5. A code on every page

Add `page-code: yes` to the front matter:

```tegas
page-code: yes
```

Each page of the PDF then has, at the foot, the title, the page number as `2/5`, a code such as `7K3M-9QXA-02TD-WZ5H` and a QR code. They say which document and which page a printed sheet claims to be.

The code helps to find sheets that were mixed up or lost by mistake. It does not stop a person who copies a code.

- Print all sheets from one PDF. Another engine version may break the pages elsewhere and print the same code.
- The 16 printed characters are for a quick look. An author can make two documents that share them. A real check compares all 52 characters in the QR code.
- A signature page has no code and is not counted in `2/5`.

**The code never proves that the words on the paper are unchanged.** Anyone can copy the code and the QR code onto a page with other words. To know what the paper should say, compare it with the PDF of the sealed file or export the source again, and read both.

- Print at full size. A page that is scaled down or cut may not scan.
- Only the PDF has the code. Word, HTML, Markdown, LaTeX and Excel do not.
- The bottom margin grows to 32 mm, so the pages may break differently.
- The code is a hash of the document. Someone who knows all of a document but a small part, such as one amount, can test guesses against it.

## 6. Check a paper that comes back

`tegas compare` lays a scan of the paper over its PDF and marks what differs. It is a **preview**. The web page [check a paper](https://straventa.github.io/tegas/app/paper.html) (`paper.html` beside the signing page) does the same in the browser, without the command, and gives the same answer. No file leaves the device.

1. Scan every page at 300 dpi, as PNG, JPEG or PDF. A phone photo works less well, and HEIC is not read.
2. Run it with the sealed file, or with the PDF that you printed:

   ```sh skip
   tegas compare scan.pdf --with signed.tegasx -o checked
   ```

3. Read the report. A page without a readable QR code needs its number: `--page 3`. The resolution (dpi) that it shows can read up to about 11 % high when a scan is uneven, finer one way than the other.
4. Open the marked pictures in `checked/` and look at every box beside the paper itself.
5. Find out who the sealed file is from with `tegas verify`. A PDF alone says nothing about where it came from.

| In the report | What it means |
|---|---|
| print differs | The paper does not show what the PDF shows there, also if a pen changed it |
| added ink | Ink where the PDF has none, such as a signature, a stamp or a note |
| covered, not checked | Print under a pen or a stamp. It may or may not be the same |
| unclear, not checked | Too faint, too blurred or too bent to compare. **This is not "unchanged"** |
| missing, twice, another document | A page was not scanned, was scanned more than once, or its code names another document or version |
| does not match the original | The print can be read but is not where the PDF has it, such as after a removed line. The whole page is marked unclear. **Check the whole page** |
| more than pictures (`not-pictures`) | A page of a scan PDF is not one picture alone (see below). It was not compared. Look at it, or save the scan as PNG or JPEG |
| page code not valid, or two that differ (`bad-code`) | The page was not compared. A person must look |
| the outer 5 mm: not checked | Said for every compared page |
| identity not checked | The scan and the original do not both have a readable page code. The report says only how the page compares, not that it is a print of this document |

The exit code is 0 when all pages were compared and nothing was found, 1 when print differs or does not match, or a page is of another document, 3 when a person must look, and 2 when it could not run. A signed paper gives 3, because of the signature. `--json` prints the report for programs.

Accepted are scan PDFs whose every page is one picture, upright or turned by quarters, with at most invisible text written straight on the page, and with no visible text, drawing, note, layer, form or script; a PDF with a text layer kept as a form, or with several pictures, must be saved as PNG or JPEG, which is also the surest format.

**The answer covers only the pictures shown in the report.** Another program may show a crafted PDF differently. Keep and use those pictures (`-o` saves them), not the scan PDF.

An encrypted PDF, or one with a filter such as JBIG2, LZW or JPEG 2000, is not read. For a scan, save it as PNG or JPEG. For the original, use a copy without a password, or the sealed file.

What the check **cannot see**:

- What a PDF reader may show of a scan PDF beyond the pictures in the report.
- The outer 5 mm of the sheet. Writing there can go unnoticed.
- Very light ink or light correction on an even area, and faint marks close to print (within about 0.5 mm).
- Text moved to another line may not be marked at all.
- Whether the paper is the sheet that was signed. A good copy, or a reprint of the same text, looks the same.
- Who wrote a mark, or whether a signature or a stamp was copied.
- The back of a sheet, or a page that was not scanned.
- Without page codes, whether a page is a print of this document at all.

The limits:

- All numbers come from **simulated** paper, not from real printers, scanners or phones ([what was measured](../../bench/paper-compare.md)). On real paper it may do worse.
- Phone photos miss more changes than a scanner, and more of their pages are not checked.
- Small marks, such as a comma, can be missed, more so under 250 dpi or in small text.
- A PDF built to do harm can still use up the memory and stop the program. Then there is no answer. Take files from people you do not know as PNG or JPEG.
- A pen signature is not judged: not whose it is, and not whether it was copied.
- Finding nothing does not show that the paper is genuine. A person looks and decides.
