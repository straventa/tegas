# Profiles

A profile says what one kind of document must have. Section 14 of [`../spec/SPEC.md`](../spec/SPEC.md) defines the file format.

These files are drafts until the first release. After a release, a file here never changes. A fix gets a new version number. `SHA256SUMS` holds the hash of each file.

Sections are found by id, not by their words. In an English document, `## Summary` has the id `summary` by itself. In another language, write the id: `## Ringkasan {#summary}`. Columns work the same way: `Hasil {enum:result #result}`.

| Profile | For | Needs these front matter keys | Needs these sections |
|---|---|---|---|
| `uat@1.0` | Test report that a client signs | client, project, version, date | summary, results, signers |
| `uat@1.1` | As `uat@1.0`, with a pass with a note, a kind of proof and a place to sign by pen | client, project, version, date | summary, results, signers |
| `deliverable@1.0` | Handover of finished work | client, project, version, date | summary, deliverables, acceptance, signers |
| `contract@1.0` | The structure of a contract | number, date, effective-date, value | parties, definitions, scope, payment, term, termination, disputes, signers |
| `sprint@1.0` | Sprint report | team, sprint, period | goal, items |
| `user-guide@1.0` | Guide for users | product, version | overview, getting-started, troubleshooting |
| `minutes@1.0` | Meeting minutes | date, start, end, place | attendees, agenda, decisions, actions |
| `record@1.0` | Record of one decision | date, owner, status | context, decision, consequences |
| `api@1.0` | HTTP or remote-call API | none | one `{api}`, and at least one `{operation}` or `{service}` |
| `config@1.0` | Configuration files | none | at least one `{data}` |
| `quotation@1.0` | Price offer | number, date, valid-until, seller, buyer, total | items, terms, signers |
| `change-request@1.0` | Change to agreed work | number, date, client, project, reference, requested-by, status, new-value | reason, changes, impact, cost, signers |
| `invoice@1.0` | Commercial invoice. **Not a tax invoice** | number, date, seller, seller-address, seller-country, buyer, buyer-address, buyer-country, payment-due, payment-method, total | items, payment, signers |
| `purchase-order@1.0` | Order to a supplier | number, date, buyer, seller, delivery-date, delivery-address, total | items, terms, signers |
| `statement-of-work@1.0` | Scope, deliverables and payment milestones | number, date, client, vendor, project, start-date, end-date, value | scope, out-of-scope, deliverables, payment, signers |
| `handover@1.0` | Handover of goods or work, such as a Berita Acara Serah Terima | number, date, place, from, to, reference | items, statement, signers |
| `handover@1.1` | As `handover@1.0`, signed by pen or by login | number, date, place, from, to, reference | items, statement, signers |
| `acceptance-record@1.0` | Acceptance of a phase, sprint or project, such as a Berita Acara | number, client, vendor, project, phase, agreement | parties, statement, signers |
| `expense-claim@1.0` | Expenses to be paid back | number, date, claimant, period, total | expenses, signers |
| `incident-review@1.0` | Review after an incident | date, owner, status, severity, started, detected | summary, impact, timeline, causes, lessons, actions, signers |
| `payment-receipt@1.0` | Receipt for money received, such as a kuitansi | number, date, received-from, received-by, payment-method, total | payments, signers |

Notes:

- In `uat@1.0`, each test marked `pass` needs at least one evidence file.
- In `uat@1.1`, a result is `pass`, `pass-with-note`, `fail`, `blocked` or `not-run`. A pass needs `proof`: `file` needs an evidence file, and `written` means that the text in `actual` is the evidence. `pass-with-note`, `blocked` and `not-run` need a `note`. The paper shows which passes have no file.
- In `handover@1.1` and `uat@1.1`, `signers` needs no `email`, and a `signature` column is a place to sign by pen (`handwritten`). An email is still needed for anyone who signs with `tegas sign`.
- In `acceptance-record@1.0`, `parties` has at least two rows, and `signers` has at least two rows and a `signature` column. `date` and `place` are optional. The check does not compare the parties with the signers.
- A place to write by hand is not a signature, and Tegas does not check what is written there.
- In `deliverable@1.0`, a `cost` section is optional. If it is there, quantity times unit price must be the amount, and a total is needed.
- `contract@1.0` checks structure only. It gives no legal advice. The total of the payment table must equal `value`, so `value` includes whatever the table includes, such as tax.
- An untagged "Total" row is an error in `uat`, `acceptance-record`, `deliverable`, `contract`, `sprint` and the nine types from `quotation` to `payment-receipt`, and a warning in the others.
- `invoice@1.0` is a commercial invoice. It is never a tax invoice or a Faktur Pajak, and it does not follow an e-invoicing standard such as EN 16931 or Peppol.
- In `quotation`, `invoice` and `purchase-order`, each line has a `kind`. A line of kind `item` needs an id, a whole quantity and a unit price, and quantity times unit price must be the amount. A part of a unit, such as 1.5 days, cannot be priced this way. A discount is a negative amount.
- Tax lines are typed amounts. They are added up, but not computed or checked against a rate.
- `invoice@1.0` needs `bank-account` if `payment-method` is `transfer`. `incident-review@1.0` needs `resolved` if `status` is `complete`.
- In `statement-of-work@1.0` the payment milestones must add up to `value`. In `change-request@1.0` the cost table must add up to `new-value`, and in `expense-claim@1.0` and `payment-receipt@1.0` the rows must add up to `total`.
- In `handover@1.0`, an item that is not `good` needs a note. In `expense-claim@1.0`, each expense needs a receipt file, except `mileage` and `per-diem`.
- Dates are not compared with each other, and delivered is not compared with ordered. The role of a signer is only text in the table; signing does not check it.
- These profiles check structure and totals only. They make no legal or tax claim. Values from a list, such as `item` or `approved-by`, show as written, in English. `uat@1.1`, `handover@1.1` and `acceptance-record@1.0` are different: they show a word for each value in English and Indonesian, and the line that names the profile shows its title. The source, the checks, JSON and CSV keep the value.

To make your own, copy a file, give it another name, and change it. Tegas shows it as "custom".
