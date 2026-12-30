# Importing a file

A YAML, JSON or TOML file becomes a `config@1.0` document, with a list of guesses to confirm.

Not kept:

- Comments, layout and the order of keys in some places.
- Anchors, aliases, tags and merge keys: the file is refused.
- Secrets, and everything below a secret key. They are replaced by a reference, and listed. The rules find common mistakes and do not prove that a file has no secrets.
- Types: apart from TOML dates and times, nothing is guessed from a text.

Refused: a root that is not a map, an empty map, text that is not in Unicode form NFC in some places, and very deep nesting.

## Markdown

A `.md` file (GitHub Flavored Markdown) becomes a draft, with a list of guesses for the types of table columns and a list of what was dropped or changed. The first `#` heading is the title, unless the metadata gives one. `$…$`, `` $`…`$ `` and `math` code blocks become formulas when Tegas maths can say them, and otherwise stay code.

Inside a line, `<br>` becomes a space and another HTML tag stays as text. Not kept: HTML blocks and comments, the lines of the metadata that the draft cannot hold, the link of a linked picture, a link with no text, the title of a link or picture, anything after the language on the line that opens a code block, the link of a formula, horizontal lines, the alignment of table columns, links that are not `https`, `http` or `mailto`, links in the title, in header cells and in columns that get a type, code marks, bold and italic in the title and in those places, bold and italic in headings, cells after the last column of a table row, link definitions that no link uses, and pictures that are not alone in their paragraph. A picture that is alone keeps its relative name; attach its file yourself. One note counts these pictures. Addresses on the web are never fetched.

### The profile of the draft

The draft of a `.md`, `.docx` or `.xlsx` file names `record@1.0`. Choose another with `--profile`:

```sh
tegas import report.md -o draft.tegas --profile uat@1.0
```

A profile of your own is found with `--profile-dir`. A profile that is not known is an error, and no file is written.

### Metadata

A line `key: value` of the block at the top is read when it is at the left edge and the value is on the same line. One pair of quotes around the value is removed.

- `title` becomes the title. A first `#` heading with the same text is left out. Another one becomes a heading.
- `lang` becomes the language of the draft.
- Any other key is kept when the profile of the draft has a field of that name and the value is right for its type.

Every other line is listed. So are lists, maps, block texts, empty values and keys that are there twice.

### Pandoc

A line that only opens or closes a `:::` block is left out, unless it is in code. `[text]{.class}` keeps only the text, and so does a heading with `{#id .class}` at its end. Each word between the braces must be `.name`, `#name` or `name=value`; other braces stay. A `{=html}` block is HTML, so it is left out and quoted. One note counts the marks.

A block at the left edge that is marked `note`, `tip`, `important`, `warning` or `caution` becomes a note, also as `callout-note` of Quarto. The draft does not keep the kind, so each kind other than `note` is listed.

### Chapters

A draft has one title. A second `#` heading, or a first one that differs from the title in the metadata, is a chapter: it becomes `##`, and the headings after it move one level down.

### Pictures and tables

`../` at the start of a picture path is removed, because an attached file may not be outside the folder of the document. A second address that would give the same path is left out and listed. A table with two columns and an empty header row gets the column names `Field` and `Value`.

### Quotes

A quote becomes a note. A code block, table, heading or quote inside it ends the note and follows it, and a quote inside a list follows the list. Each is listed.

## Word

- A contents list (a Word table of contents) becomes `contents: N` in the front matter, with N from the levels that the list shows. A line is left out only when it says what a heading says, without the tab and page number. Every other line stays as a paragraph.
- A table of one cell that Tegas wrote for a note becomes a note again. So do paragraphs in a row whose style name has `quote` in it. A heading, code or quote inside a note ends the note, follows it and is listed.
- A `Caption` paragraph below a picture that says only the description of the picture is left out.

## Word and Excel with an embedded source

`--use-source` writes the source that the file holds, when it shows the same content as the file. It writes no pictures, because the source names its own files. If the source names a profile of your own, give its folder with `--profile-dir`, or its labels, words and title cannot be compared. Text that was written into a place for a pen is a difference.

A formula between dollar signs gets a note to check it when it has no LaTeX command and could be money or a name: two letters side by side, a first character that is not a letter, an operator such as `/` at the end, or a letter right after the closing `$`. A `$$…$$` formula gets one when it has two letters side by side or no letter or digit, or when it starts with something else than a letter and has text beside it. A formula written `` $`x`$ `` gets no note.

A note quotes at most 500 characters of what was left out, and the list has at most 200 entries; its last entry says when there was more. The dollar signs of a formula and the marks of Markdown itself are not listed. A value in a column that gets a type is written in the spelling of the format, so `Rp 5.000` becomes `IDR 5000`; the guesses name those columns.

## LaTeX

There is no `.tex` import. Turn the file into Markdown with [Pandoc](https://pandoc.org/) and import that:

```sh
pandoc -f latex -t gfm report.tex -o report.md
tegas import report.md -o draft.tegas
```

