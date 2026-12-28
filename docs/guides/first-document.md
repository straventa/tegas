# Write your first document

You start in an empty folder, with only the `tegas` program. You write a quotation, read what it needs, change it, fix a wrong total and make a PDF and a Word file. It takes 10 minutes. All names are made up.

Install Tegas first: see [Install](../../README.md#install). No clone of this repository is needed.

## 1. Start the document

```sh
mkdir my-quotation
cd my-quotation
tegas new quotation -o quotation.tegas
tegas check quotation.tegas
```

```text
quotation.tegas: 0 format errors. Facts, names and legal terms were not checked. 0 warnings.
```

`new` writes a complete example that you then change. It never replaces a file. Without `-o` it prints the document.

`tegas profiles` lists the types that you can give to `new`. Some types have an Indonesian example too: add `--lang id`. An example can name pictures or logs that you must add, such as `tegas new uat`. `new` then says which files are missing.

## 2. See what a quotation needs

```sh
tegas profiles quotation
```

```text
quotation@1.0: Quotation (released)

Front matter keys
  format             required; 1
  profile            required; name@version
  title              required; text
  lang               optional; language
  theme              optional; name@version
  number             required; text
  date               required; date
  seller             required; text
  seller-address     optional; text
  seller-country     optional; country
  seller-npwp        optional; npwp
  buyer              required; text
  buyer-address      optional; text
  buyer-country      optional; country
  buyer-npwp         optional; npwp
  total              required; money
  valid-until        required; date
  payment-terms      optional; text

Sections and table columns
  items (required, table rows: at least 1)
    kind               required; one of: item, discount, tax, shipping, other
    item               required; any type
    amount             required; money
    id                 required when kind is item, no value twice; id
    qty                required when kind is item; count
    unit-price         required when kind is item; money
  terms (required)
  signers (required, table rows: at least 1)
    name               required; text
    organisation       required; text
    email              required, no value twice; email
    role               required; one of: prepared-by, approved-by, accepted-by

Signer roles: prepared-by, approved-by, accepted-by

Rules
  In `items`, `amount` is `qty` times `unit-price` in each row.
  Each table in `items` has a {total} row and adds up `amount`.
  The total of `amount` in `items` is the same as `total`.
  A row that looks like a total but is not tagged as one is an error.

A section key is written after its heading, as {#key}.
A column key is written in its header cell, as {type #key}.
```

This is what `check` holds a quotation to. A required key or column must be there and must not be blank.

## 3. Make it yours

Open `quotation.tegas` in any text editor. The part between the two `---` lines holds the facts about the document. Below it are headings, text and tables.

Change the seller from `Sample Studio Ltd` to another name, here `Bright Studio Ltd`. It is there twice: at the top and in the signature table. The commands here do the same as an editor, so that you can copy them:

```sh
sed 's/Sample Studio Ltd/Bright Studio Ltd/g' quotation.tegas > next.tegas
mv next.tegas quotation.tegas
tegas check quotation.tegas
```

```text
quotation.tegas: 0 format errors. Facts, names and legal terms were not checked. 0 warnings.
```

## 4. Get a total wrong

The client wants three training sessions, not two. In the row `L4`, change `Qty` from `2` to `3` and `Amount` from `USD 600` to `USD 900`. Leave the totals as they are:

```sh
sed '/| L4 /{s/| 2  /| 3  /;s/USD 600/USD 900/;}' quotation.tegas > next.tegas
mv next.tegas quotation.tegas
tegas check quotation.tegas
```

```text
quotation.tegas:25:154: error T1602: The rows add up to USD 12000, but the cell says USD 11700. Check the rows and the total.
quotation.tegas:28:154: error T1602: The rows add up to USD 12399, but the cell says USD 12099. Check the rows and the total.
quotation.tegas: 2 errors. 0 warnings.
```

Each line gives the file, the line, the column, a code and what to do. The command ends with exit code 1, and a document with an error gives no PDF.

## 5. Fix it

Tegas checks the sums. It does not write them, and it does not work out the tax. The new subtotal is `USD 12000`. Less the discount of `USD 600`, 9% tax is `USD 1026`, so the total is `USD 12426`. Change the three rows and the `total` line at the top:

```sh
sed -e '/\[Subtotal\]/s/USD 11700/USD 12000/' \
    -e '/GST 9%/s/USD 999 /USD 1026/' \
    -e '/\[Total\]/s/USD 12099/USD 12426/' \
    -e 's/^total: USD 12099$/total: USD 12426/' \
    quotation.tegas > next.tegas
mv next.tegas quotation.tegas
tegas check quotation.tegas
```

```text
quotation.tegas: 0 format errors. Facts, names and legal terms were not checked. 0 warnings.
```

## 6. Make the PDF and the Word file

```sh
tegas export pdf quotation.tegas -o quotation.pdf
tegas export docx quotation.tegas -o quotation.docx
```

No output means that it worked. Open the two files.

## Next

- [From an invoice to PDF, Excel and Word](invoice-to-pdf-and-excel.md) shows styles, Excel and reading a Word file back.
- [Sign a contract with several people](contract-signatures.md). Signatures are previews.
- [Make your own document type](own-document-type.md) when no type fits.
