# Stability and exit

Tegas is early work. Signatures are previews: do not use them for real sign-offs.

## What stays the same

- **Released profiles and themes never change.** A fix gets a new version number. Their hashes are in [`profiles/SHA256SUMS`](../profiles/SHA256SUMS) and [`themes/SHA256SUMS`](../themes/SHA256SUMS), and `verify` fails a changed copy under a released name.
- **A document names its versions**, such as `format: 1` and `profile: handover@1.1`. A newer profile does not change it.

## What is not stable yet

The [format](../spec/SPEC.md) and [sealed files](../spec/SEAL.md) are drafts. Nothing in the format is frozen until spec version 1.0 is declared.

`tegas compare`, which checks a scan of a printed paper against its PDF, is a preview. Its report, its JSON and what it marks may change in any version. Its numbers are from [simulated paper](../bench/paper-compare.md) only. It does not check the outer 5 mm of a sheet, and finding nothing does not show that a paper or a signature is genuine ([what it cannot see](guides/paper-and-digital-signing.md#6-check-a-paper-that-comes-back)).

## What a new engine version means for sealed files

The engine makes the PDF. A sealed file names the engine that made its PDF. `verify` makes the PDF again and compares every byte, but only with that engine or one that makes the same bytes.

| Engine of the sealed file | What this version of Tegas (engine 0.4.0) does |
|---|---|
| 0.4.0 | checks the PDF |
| 0.3.0 | checks the PDF, as 0.4.0 makes the same bytes |
| 0.2.0 | checks the PDF, as 0.4.0 makes the same bytes |
| 0.1.1 | does not check the PDF (S3007). Build the git tag `engine-0.1.1` |
| newer than 0.4.0 | does not check the PDF (S3007) and asks for an update |

A file that uses `page-code: yes` is new in engine 0.4.0. An older program reports it as failed (S3001, the key is not known) as well as newer (S3007). Use 0.4.0 or later for such a file.

"Not checked" is not a pass. `finalize` needs the PDF check, so finish a file of an engine that is not the same with its own engine. A later version may make other bytes. Keep the program that you signed with.

## Leave with your content

A `.tegas` file is plain UTF-8 text that you can read without Tegas. To move it elsewhere:

```sh skip
tegas export docx report.tegas -o report.docx   # Word
tegas export md report.tegas -o report.md       # Markdown
tegas export html report.tegas -o report.html   # HTML
tegas tree report.tegas > report.json           # the whole document as JSON
```

`tegas export json` writes only the `{data}` sections. `tegas export csv` writes one table. Some exports leave things out, such as tags, ids and the theme ([what each one does](../spec/TARGETS.md)). Word, Markdown and HTML show the document and are not the source: keep the `.tegas` file too.

A sealed `.tegasx` file is a zip with files stored uncompressed. Any zip program takes out `document.tegas`, `document.pdf`, the profile, the theme, the attachments and the signatures. No export carries a signature. Only the sealed file does, so keep it.

## If the project stops

- The code and the specs are in the repository under the Apache 2.0 licence. You can copy it and build it with Git and Rust. A build downloads its libraries, so keep a copy of them too if you need to build without the network.
- Tegas uses no server of ours to seal, sign or verify. The web pages can be hosted by you ([web/README.md](../web/README.md)).
- Release downloads and the web site are on GitHub. Keep your own copy of the program.
- To check a login signature you need the key that the login provider used at that time. Providers change keys. Keep your key list (`keys.json`, see [Keys and settings](../README.md#keys-and-settings)).
- A login needs the provider and your own app registration there. Without them you cannot make new login signatures.
- A second [verifier](../conformance/verifier/verify.py), written from the spec, is partial and never gives a full pass.
