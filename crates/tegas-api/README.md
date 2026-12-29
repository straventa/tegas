# tegas-api

The Tegas engine with JSON in and out. The Python, Node and C bindings in
[`bindings/`](../../bindings) use it. It holds no rules of its own: it calls the
same crates as the `tegas` command.

It reads no files and uses no network. The only outside thing it reads is the
clock, for `verify` without `now`.

`tegas_api::call(request) -> response`, both JSON text. Every content of a file
is base64 (standard, with padding). Unknown members are an error. A request may
have at most 700 MiB, which holds the largest files that `tegas verify` reads.

| `op` | Members of the request | Members of the answer |
|---|---|---|
| `check` | `document`, `attachments`, `baseline`, `profiles`; or with `against`: `name`, `data` | `errors`, `warnings`, `profile`, `diagnostics`, `note`; with `against`: `diagnostics`, `schema-diagnostics` |
| `fmt` | `document` | `changed`, `refused`, `diagnostics`, `text` |
| `tree` | `document`, `positions`, `profiles` | `tree`, `diagnostics` |
| `export` | `document`, `to`, `attachments`, `baseline`, `profiles`, `themes`, `section`, `record`, `allow`, `tables-only`, `embed-source` | `output`, `diagnostics`, `files`, `warnings` |
| `import` | `file`, `name`, `title`, `use-source`, `themes`, `profile`, `profiles` | `draft`, `guesses`, `dropped`, `source`, `notes`, `files` |
| `verify` | `sealed`, `final-pdf`, `trusted`, `keys`, `newer`, `expect-author`, `require-profile`, `roots`, `now` | as `tegas verify --format json` |

- `attachments`, `profiles` and `themes` are objects: name to content.
- As in the command, only the files that the document names count. Others in
  `attachments` are ignored. The limit of 100 MiB in `export` is for the named
  files together. If the document names both `a.png` and `A.png`, both are
  reported as missing.
- `to` is a target of `tegas export`. `files` holds the pictures of a `latex`
  file, as `{"name", "data"}`: they must be beside it. It is empty for every
  other target.
- `import` takes the files of `tegas import`, by the ending of `name`.
  `profile` is the `name@version` of the draft of a Word, Excel or Markdown
  file, `record@1.0` if it is not there. `profiles` also serves to compare an
  embedded source. With `use-source`, `files` is empty.
- `against` is the name of a record. Then `document` is the schema, `name` names the checked file (it must end in `.json`, `.yaml`,
  `.yml` or `.toml`) and `data` is its content. The answer always has both
  `diagnostics` (the checked file) and `schema-diagnostics` (the schema). If the
  schema has errors, the file is not checked and `diagnostics` is empty.
- `newer` is a list of `{"name", "data"}`, with no other member. `roots` is an object with the lists
  `timestamp`, `e-meterai` and `certified` of DER certificates.
- Without `trusted` only the built-in trusted list is used, and without `keys`
  there are no provider keys. Your `~/.config/tegas` is not read.

Every answer has `exit-code`, as the command would end: 0 all is right, 1 the
document or the sealed file has errors, 3 `verify` could not check something.
2 means the call could not run; then `error` says why.

## Memory

PDF export and `verify` of a sealed file draw the PDF, and hold every picture
decoded while they do. The pictures of one document may have 220 million pixels
together. Give such a call about 1 GB of free memory for photographs without
transparency, and 2 GB for the worst case, pictures with 16 bits for each colour
and transparency. A very small file can claim that many pixels, so set a memory
limit around a process that takes files from strangers.

A character that the PDF or LaTeX fonts do not have gives `exit-code` 2, and
`error` has a line for each with its line and column.

Signing is not here. It stays in the command and the signing page. Signatures
are previews. Do not use them for real sign-offs.
