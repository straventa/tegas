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
