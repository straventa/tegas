// The page layout. The settings in `th` come from the theme. Everything from the
// document is in `d` and is only ever placed as a value: there is no `eval` here.
#let d = sys.inputs.doc

// The QR code of a page code: 33 modules and a quiet zone of 4 on each side.
#let dot = 0.5mm
#let side = 41 * dot

// A page code needs room in the bottom margin.
#let th = if "code" in d { th + (margin: th.margin + (bottom: calc.max(th.margin.bottom, side + 11.5mm))) } else { th }

// A line may break at this mark. It becomes an empty box, so that no character
// is added to the text of the PDF.
#let mark = "\u{fdd0}"
#show mark: box()

// The layout choices in force: those of the theme, or the plain ones for the
// signature page and for a title or front matter that is too long.
#let lay = d.lay.choices

// The title in the footer is one line. A long one is cut; page 1 shows all.
#let footer-title() = layout(room => {
  let fits(t) = measure(t).width <= room.width
  if fits(d.short) { d.short } else {
    let all = d.short.clusters()
    let (low, high) = (0, all.len())
    while low < high {
      let middle = calc.quo(low + high + 1, 2)
      if fits(all.slice(0, middle).join() + "…") { low = middle } else { high = middle - 1 }
    }
    all.slice(0, low).join() + "…"
  }
})

// The QR code of one page, always black on white. All dark modules are one curve, so that no seam
// shows between them.
#let qr(runs) = box(width: side, height: side, fill: white, place(top + left, dx: 4 * dot, dy: 4 * dot, curve(
  fill: black,
  stroke: none,
  ..runs.map(((x, y, w)) => {
    let (left, right, top, bottom) = (x * dot, (x + w) * dot, y * dot, (y + 1) * dot)
    (curve.move((left, top)), curve.line((right, top)), curve.line((right, bottom)), curve.line((left, bottom)), curve.close(mode: "straight"))
  }).flatten(),
)))

// The footer of a page with a code: the title, then the page and the code, and
// the QR code at the right. A centered footer has as much room left of the text.
// Where the page and the code do not fit on one line, they take two, and the
// code gets as small as its column needs.
#let coded-footer() = layout(room => {
  let number = counter(page).display("1/1", both: true)
  let code-text(size) = box(text(font: d.mono, size: size, features: (calt: 0), d.code.text))
  let one = box({
    number
    h(1.5em)
    code-text(text.size)
  })
  let centered = lay.footer == "centered"
  // On a narrow page the room left of a centered text goes to the text.
  let spare = if centered and measure(one).width <= room.width - 2 * side - 8mm { side } else { 0mm }
  let column = room.width - side - spare - if centered { 8mm } else { 4mm }
  let numbers = if measure(one).width <= column { one } else {
    let full = measure(code-text(text.size)).width
    block(number)
    block(above: 0.5em, code-text(text.size * calc.min(1.0, column / full)))
  }
  let words = {
    block(footer-title())
    block(above: 0.5em, numbers)
  }
  // The first pass has no QR codes yet.
  let code = qr(d.code.pages.at(counter(page).get().first() - 1, default: ()))
  if centered {
    grid(columns: (spare, 1fr, side), column-gutter: 4mm, align: (left + bottom, center + bottom, right + bottom), [], words, code)
  } else {
    grid(columns: (1fr, side), column-gutter: 4mm, align: (left + bottom, right + bottom), words, code)
  }
})

// Page furniture. It is behind the text, in the margins, and is an artifact.
#let edge = if lay.edge == "top" {
  place(top, rect(width: 100%, height: 5mm, fill: th.accent))
} else if lay.edge == "side" {
  place(left, rect(width: 7mm, height: 100%, fill: th.accent))
} else if lay.edge == "frame" {
  place(top + left, dx: 8mm, dy: 8mm, rect(width: 100% - 16mm, height: 100% - 16mm, stroke: 0.75pt + th.accent))
}

#set document(title: d.title)
#set text(
  font: (d.font, d.mono),
  size: th.size,
  fill: th.text,
  lang: d.lang,
  region: d.region,
  hyphenate: false,
  ligatures: false,
  // No contextual forms: a font may show `2x4` with a multiplication sign.
  features: (calt: 0),
  top-edge: 0.8em,
  bottom-edge: -0.2em,
)
#set page(
  paper: th.paper,
  margin: th.margin,
  fill: th.background,
  background: edge,
  footer: context {
    // With a page code the footer has room for three lines of 14 pt.
    set text(size: if "code" in d { calc.min(th.footer, 14pt) } else { th.footer }, fill: th.muted)
    if lay.footer == "ruled" { line(length: 100%, stroke: 0.75pt + th.accent); v(-0.6em) }
    if "code" in d { coded-footer() } else {
      grid(
        columns: if lay.footer == "centered" { (1fr,) } else { (1fr, auto) },
        align: if lay.footer == "centered" { center } else { auto },
        row-gutter: 0.3em,
        column-gutter: 1em,
        footer-title(),
        // The signature page is added to another file, so it has no number.
        if d.kind == "document" { counter(page).display("1 / 1", both: true) },
      )
    }
  },
)
// The code starts close under the text, so that a printer can reach it.
#set page(footer-descent: 2mm) if "code" in d
#set par(leading: th.leading, spacing: th.leading + 0.6em, justify: false)
#show link: set text(fill: th.accent)
#show link: underline
#show raw: set text(font: d.mono, size: th.code, features: (calt: 0))
// The maths font is loaded only for a document with a formula.
#show math.equation: set text(font: "Libertinus Math")
#set raw(theme: none)
#set heading(numbering: none)
#show heading: set block(above: 1.3em, below: 0.7em, sticky: true)
#show heading: set par(leading: 0.3em)
#show heading.where(level: 1): set text(size: th.headings.at(0))
#show heading.where(level: 2): set text(size: th.headings.at(1))
#show heading.where(level: 3): set text(size: th.headings.at(2))
#show heading.where(level: 4): set text(size: th.headings.at(3))
#show heading.where(level: 5): set text(size: th.headings.at(4), fill: th.muted)
#show title: set text(size: th.title, weight: "bold")
#show title: set par(leading: 0.3em)
#show title: set text(font: (d.display, d.mono))
#show heading: set text(font: (d.display, d.mono))
// Only rules on the block of a heading, so that its tags stay as they are.
#show: body => {
  if lay.headings == "ruled" {
    show heading.where(level: 1): set block(width: 100%, above: 1.6em, inset: (top: 0.45em), stroke: (top: 1.5pt + th.accent))
    body
  } else if lay.headings == "marker" {
    show heading.where(level: 1): set block(inset: (left: 0.6em, y: 0.1em), stroke: (left: 4pt + th.accent))
    body
  } else if lay.headings == "band" {
    show heading.where(level: 1): set block(width: 100%, fill: th.accent, inset: (x: 0.5em, y: 0.35em))
    show heading.where(level: 1): set text(fill: th.background)
    show heading.where(level: 1): it => { show link: set text(fill: th.background); it }
    body
  } else if lay.headings == "centered" {
    show heading.where(level: 1): set align(center)
    show heading.where(level: 2): set align(center)
    body
  } else if lay.headings == "hanging" {
    // Lower headings move in with the text. The block keeps them with it.
    show heading.where(level: 1): set text(fill: th.accent)
    show heading.where(level: 2): set block(width: 100%, inset: (left: 20%))
    show heading.where(level: 3): set block(width: 100%, inset: (left: 20%))
    show heading.where(level: 4): set block(width: 100%, inset: (left: 20%))
    show heading.where(level: 5): set block(width: 100%, inset: (left: 20%))
    body
  } else { body }
}
#set list(indent: 0.2em, body-indent: 0.7em)
#set enum(indent: 0.2em, body-indent: 0.7em)

// A formula is built from its tree with the maths functions. A letter or sign
// is a symbol, so that Typst spaces and slants it as maths.
#let align-point = $&$.body
#let join(all) = all.join(default: [])
#let sign(c) = [#symbol(c)]
#let maths(nodes) = {
  // Each part names the parts that it holds, which are built before it. A
  // string alone is a sign or a number.
  let done = ()
  for n in nodes {
    done.push(
      if type(n) == str { if n.clusters().len() == 1 { sign(n) } else { [#n] } }
      else if type(n) == array { join(n.map(i => done.at(i))) }
      else if n.k == "frac" { math.frac(done.at(n.a), done.at(n.b)) }
      else if n.k == "binom" { math.binom(done.at(n.a), done.at(n.b)) }
      else if n.k == "root" { math.root(if n.i != none { done.at(n.i) }, done.at(n.x)) }
      else if n.k == "attach" {
        let top = if n.t != none { done.at(n.t) }
        if n.p > 0 { top = math.primes(n.p) + top }
        // Only a large operator takes limits; other scripts stay at its corner.
        let base = done.at(n.x)
        if not n.l { base = math.scripts(base) }
        math.attach(base, t: top, b: if n.b != none { done.at(n.b) })
      }
      else if n.k == "op" { math.op(n.t, limits: n.limits) }
      else if n.k == "fence" {
        // A side without a delimiter is an empty space, so that the first or
        // last sign inside is not stretched in its place.
        let side(c) = if c == none { h(0pt) } else { sign(c) }
        math.lr(join((side(n.o), done.at(n.x), side(n.c))))
      }
      else if n.k == "style" {
        let body = join(n.x.map(sign))
        if n.s == "bb" { math.bb(body) }
        else if n.s == "cal" { math.cal(body) }
        else if n.s == "bf" { math.bold(math.upright(body)) }
        else { math.upright(body) }
      }
      else if n.k == "text" { math.upright(text(font: (d.font, d.mono), n.t)) }
      else if n.k == "accent" { math.accent(done.at(n.x), symbol(n.a)) }
      else if n.k == "over" { math.overline(done.at(n.x)) }
      else if n.k == "under" { math.underline(done.at(n.x)) }
      else if n.k == "space" { h(n.w * 1em) }
      else if n.n == "cases" {
        math.cases(..n.rows.map(cells => cells.map(i => done.at(i)).join(h(1em) + align-point)))
      }
      else if n.n == "aligned" {
        // The cells are aligned to the right and to the left in turn.
        join(n.rows.map(cells => join(cells.enumerate().map(((i, place)) => {
          if i > 0 { align-point }
          if i > 0 and calc.even(i) { h(1em) }
          done.at(place)
        }))).intersperse(linebreak()))
      }
      else {
        let delim = (matrix: none, pmatrix: "(", bmatrix: "[", Bmatrix: "{", vmatrix: "|", Vmatrix: "‖")
        math.mat(delim: delim.at(n.n), ..n.rows.map(cells => cells.map(i => done.at(i))))
      }
    )
  }
  done.last()
}

// A formula is never cut: one that is wider than its page stops the export.
// `depth` is how deep in lists it stands; a table makes itself fit.
#let formula(n, block) = {
  let body = maths(n.x)
  let shown = math.equation(block: block, alt: n.src, body)
  if not block { shown = box(shown) }
  if n.depth == none { shown } else {
    context {
      let room = page.width - th.margin.left - th.margin.right
      // A formula on its own line at the top level keeps the full width.
      if lay.headings == "hanging" and not (block and n.depth == 0) { room *= 0.8 }
      room -= (n.depth * 2.5em).to-absolute()
      let whole = if block { math.display(body) } else { body }
      if measure(math.equation(block: false, whole)).width > room { panic("tegas-wide-formula") }
      shown
    }
  }
}

#let inline(n) = {
  if type(n) == str { n }
  else if type(n) == array { n.map(inline).join() }
  else if n.k == "code" { raw(n.t) }
  else if n.k == "emph" { emph(inline(n.c)) }
  else if n.k == "strong" { strong(inline(n.c)) }
  else if n.k == "keep" { box(inline(n.c)) }
  else if n.k == "mono" { text(font: d.mono, size: 0.92em, features: (calt: 0), inline(n.c)) }
  else if n.k == "url" { link(n.u, inline(n.c)) }
  else if n.k == "jump" { link(label(n.u), inline(n.c)) }
  else if n.k == "anchor" [#metadata(none)#label(n.u)]
  else if n.k == "math" { formula(n, false) }
}

#let pairs(rows) = grid(
  columns: (auto, 1fr),
  column-gutter: 1.2em,
  row-gutter: 0.55em,
  ..rows.map(((k, v)) => (text(fill: th.muted, k), v)).flatten(),
)

#let sides = th.margin.left + th.margin.right

// The width of the widest piece that no line can break, in a list of words.
#let widest(words, style) = calc.max(0pt, ..words.map(t => {
  t.split(regex("[ \n\u{fdd0}]")).map(w => measure(style(w)).width)
}).flatten())

// A bordered form: each fact is a row with its label on the fill colour.
#let boxed(rows) = grid(
  columns: (30%, 1fr),
  inset: (x: 6pt, y: 5pt),
  stroke: 0.5pt + th.line,
  fill: (x, y) => if x == 0 { th.fill },
  ..rows.map(((k, v)) => (text(fill: th.muted, k), v)).flatten(),
)

// Label above value, in two or three columns, read row by row.
#let columned(rows, count) = grid(
  columns: (1fr,) * count,
  column-gutter: 1.2em,
  row-gutter: 0.9em,
  ..rows.map(((k, v)) => { text(fill: th.muted, k); linebreak(); strong(v) }),
)

#let stacked(rows) = grid(
  row-gutter: 0.8em,
  ..rows.map(((k, v)) => { text(fill: th.muted, k); linebreak(); v }),
)

// A form with columns is used only where every word fits its column. Else the
// facts are a list, or label above value over the whole width: no word is
// printed over another.
#let facts(rows) = if rows.len() > 0 {
  set text(size: th.table)
  context {
    let room = page.width - sides
    let plain(w) = text(size: th.table, w)
    let labels = rows.map(((k, v)) => k)
    let values = rows.map(((k, v)) => v)
    let (label, value) = (widest(labels, plain), widest(values, plain))
    // In a list the label column takes each label whole.
    let names = calc.max(0pt, ..labels.map(k => measure(plain(k)).width))
    let count = if room / th.table >= 45 { 3 } else { 2 }
    let column = (room - (count - 1) * 1.2 * th.table) / count
    if lay.facts == "form" and label <= 0.3 * room - 12pt and value <= 0.7 * room - 12pt {
      boxed(rows)
    } else if lay.facts == "columns" and label <= column and widest(values, w => strong(plain(w))) <= column {
      columned(rows, count)
    } else if names + value + 1.2 * th.table <= room {
      pairs(rows)
    } else {
      stacked(rows)
    }
  }
}

// The pieces of a cell that no line can break.
#let units(n) = {
  let split(t) = t.split(regex("[ \n\u{fdd0}]"))
  if type(n) == str { split(n).map(w => [#w]) }
  else if type(n) == array { n.map(units).sum(default: ()) }
  else if n.k == "code" { split(n.t).map(w => raw(w)) }
  else if n.k == "keep" or n.k == "math" { (inline(n),) }
  else if n.k == "emph" { units(n.c).map(w => emph(w)) }
  else if n.k == "strong" { units(n.c).map(w => strong(w)) }
  else if n.k == "mono" { units(n.c).map(w => text(font: d.mono, size: 0.92em, w)) }
  else if n.k == "anchor" { () }
  else { units(n.c) }
}

#let in-table(size, body) = {
  set text(size: size)
  set par(leading: 0.35em)
  set text(number-width: "tabular") if d.lay.tabular
  show raw: set text(size: size)
  body
}

// Columns get at least the width of their longest piece. A table that is too
// wide gets smaller text, never below 6 pt, then a landscape page. If it still
// does not fit, there is no PDF.
// `lead` holds the headings that must stay with a table that gets its own page.
#let data-table(n, lead: none) = context {
  let base = th.table
  let width(body) = measure(in-table(base, body)).width
  // A column with a place for a pen. Each cell of a data row is a box of at
  // least 40 mm by 25 mm, and smaller letters do not make it smaller.
  let pens = n.head.map(h => h.at("pen", default: false))
  let boxed-cell(row, i) = pens.at(i) and not row.total
  let cells = n.rows.map(row => row.cells.enumerate().map(((i, cell)) => {
    if boxed-cell(row, i) { block(width: 0pt, height: 25mm, breakable: false) }
    else {
      let body = inline(cell)
      if row.total { strong(body) } else { body }
    }
  }))
  let narrow = n.head.map(h => calc.max(0pt, ..units(h.name).map(u => width(strong(u)))))
  let wide = n.head.map(h => width(strong(h.name)))
  for (row, shown) in n.rows.zip(cells) {
    for (i, cell) in row.cells.enumerate() {
      let pieces = units(cell).map(u => width(if row.total { strong(u) } else { u }))
      narrow.at(i) = calc.max(narrow.at(i), ..pieces)
      wide.at(i) = calc.max(wide.at(i), width(shown.at(i)))
    }
  }

  let tries = ()
  if lay.wide == "turn" {
    let across = calc.max(page.width, page.height) - sides
    tries.push((flipped: false, room: page.width - sides, size: base, inset: 5pt))
    tries.push((flipped: true, room: across, size: base, inset: 5pt))
    if base > 12pt { tries.push((flipped: true, room: across, size: 12pt, inset: 4pt)) }
  }
  for flipped in (false, true) {
    let room = if flipped { calc.max(page.width, page.height) - sides } else { page.width - sides }
    for (size, inset) in ((base, 5pt), (calc.min(base, 7.5pt), 3pt), (6pt, 2.5pt)) {
      tries.push((flipped: flipped, room: room, size: size, inset: inset))
    }
  }
  let count = n.head.len()
  let scaled(all, t) = all.enumerate().map(((i, w)) => calc.max(w * (t.size / base) + 2 * t.inset + 0.2pt, if pens.at(i) { 40mm } else { 0pt }))
  let choice = tries.find(t => scaled(narrow, t).sum() <= t.room)
  if choice == none { panic("tegas-too-wide") }
  let low = scaled(narrow, choice)
  let high = scaled(wide, choice).zip(low).map(((h, l)) => calc.max(h, l))
  // Narrow columns get all they want. The wide ones share the rest evenly.
  let capped(level) = low.zip(high).map(((l, h)) => calc.max(l, calc.min(h, level)))
  let widths = if high.sum() <= choice.room { high } else {
    let (least, most) = (0pt, choice.room)
    for _ in range(24) {
      let middle = (least + most) / 2
      if capped(middle).sum() <= choice.room { least = middle } else { most = middle }
    }
    capped(least)
  }

  // A row stays on one page only if it is surely shorter than a page.
  let sheet = if choice.flipped { calc.min(page.width, page.height) } else { page.height }
  let tallest = (sheet - th.margin.top - th.margin.bottom) * 0.4
  let whole = n.rows.zip(cells).map(((row, shown)) => not row.long or shown.enumerate().all(((i, body)) => {
    measure(block(width: widths.at(i) - 2 * choice.inset, in-table(choice.size, body))).height < tallest
  }))

  let result = in-table(choice.size, table(
    columns: widths,
    inset: (x: choice.inset, y: 4.5pt),
    align: (x, y) => top + if n.right.at(x) { right } else { left },
    stroke: (x, y) => {
      if lay.tables == "open" {
        (
          top: if y == 0 { 1pt + th.text },
          bottom: if y == 0 { 0.5pt + th.text } else if y == n.rows.len() { 1pt + th.text },
        )
      } else if lay.tables == "grid" { 0.5pt + th.line }
      else if lay.tables == "stripes" { none }
      else { (bottom: 0.5pt + th.line) }
    },
    fill: (x, y) => {
      if lay.tables == "open" { none }
      else if lay.tables == "stripes" {
        // A total row has no fill, so that it never looks like a common row.
        if y == 0 { th.accent } else if calc.even(y) and not n.rows.at(y - 1).total { th.fill }
      }
      else if y == 0 or n.rows.at(y - 1).total { th.fill }
    },
    table.header(repeat: true, ..n.head.map(h => {
      // Text on the accent colour is in the background colour.
      if lay.tables == "stripes" { text(fill: th.background, strong(h.name)) } else { strong(h.name) }
    })),
    ..n.rows.enumerate().map(((r, row)) => cells.at(r).enumerate().map(((i, body)) => {
      if boxed-cell(row, i) {
        table.cell(breakable: not whole.at(r), stroke: 0.5pt + th.muted, body)
      } else if row.total {
        table.cell(breakable: not whole.at(r), stroke: (top: 1pt + th.accent, bottom: 1pt + th.accent), body)
      } else {
        table.cell(breakable: not whole.at(r), body)
      }
    })).flatten(),
  ))
  // A short table stays on one page in the newer styles, so that its head and a
  // single row are not left at the foot of a page.
  if lay != (title: "plain", facts: "list", headings: "plain", tables: "rows", edge: "none", footer: "split", wide: "shrink") and n.rows.len() <= 12 and whole.all(x => x) and measure(block(width: widths.sum(), result)).height < tallest {
    result = block(breakable: false, result)
  }
  if choice.flipped { page(flipped: true, { lead; result }) } else { lead; result }
}

// A block for each signer, two beside each other: who it is, a line for each
// fact with room to write what is blank, and a box to sign in. Where a word or a
// block does not fit, it is a table like any other. Each table layout has its
// own look: a form, blocks under a line, a line to sign on, or a filled head.
#let signature-blocks(n, lead: none) = context {
  let room = page.width - sides
  let inset = 6pt
  let look = lay.tables
  let line = 0.5pt + th.muted
  let gap = if look == "grid" { 0mm } else { 8mm }
  let small(body) = in-table(th.table, body)
  let heading-lines(row) = n.signers.head.map(i => row.cells.at(i)).filter(c => c.len() > 0)
  let label(i) = text(fill: th.muted, n.head.at(i).name + ":")
  let words = n.rows.map(row => {
    heading-lines(row).map(units).sum(default: ()).map(strong)
    n.signers.lines.map(l => units(n.head.at(l.i).name + ":") + units(row.cells.at(l.i))).sum(default: ())
  }).sum()
  let widest-word = calc.max(0pt, ..words.map(w => measure(small(w)).width))
  let across = if widest-word + 2 * inset <= (room - gap) / 2 { 2 } else { 1 }
  let width = (room - gap * (across - 1)) / across
  let first = if look == "grid" { (fill: th.fill, stroke: line, align: center + horizon) }
    else if look == "stripes" { (fill: th.accent, align: left + horizon) }
    else if look == "open" { (stroke: (top: 1pt + th.text), align: left + bottom) }
    else { (stroke: (bottom: 1.5pt + th.accent), align: left + bottom) }
  let pairs = n.rows.chunks(across).map(pair => {
    let head = pair.map(row => grid.cell(..first, {
      set text(fill: if look == "stripes" { th.background } else { th.text })
      heading-lines(row).enumerate().map(((i, c)) => {
        if i + 1 == heading-lines(row).len() { strong(inline(c)) } else { inline(c) }
      }).join(linebreak())
    }))
    let lines = n.signers.lines.enumerate().map(((at, l)) => {
      let next = n.signers.lines.at(at + 1, default: (pen: true))
      let edges = if look == "grid" { (left: line, right: line, bottom: if l.pen or next.pen { line }) }
        else if l.pen and look == "open" { (bottom: 0.5pt + th.text) }
        else if l.pen { line }
      let back = if look == "stripes" and not l.pen { th.fill }
      pair.map(row => {
        let value = row.cells.at(l.i)
        let least = if l.pen { 25mm } else if value.len() == 0 { 8mm } else { 0pt }
        // The height of a line that is blank, next to the text of the line.
        grid.cell(stroke: edges, fill: back, align: top + left, grid(
          columns: (0pt, 1fr),
          block(height: least),
          { label(l.i); if value.len() > 0 { [ ]; inline(value) } },
        ))
      })
    })
    small(grid(columns: (width,) * pair.len(), column-gutter: gap, inset: (x: inset, y: 4.5pt), ..head, ..lines.flatten()))
  })
  let tallest = (page.height - th.margin.top - th.margin.bottom) * 0.8
  if widest-word + 2 * inset > width or pairs.any(p => measure(p).height > tallest) { data-table(n, lead: lead) }
  else { lead; pairs.map(p => block(breakable: false, p)).join() }
}

#let picture(n) = {
  let shown = layout(room => {
    let natural = measure(image(n.data, alt: n.alt))
    let tallest = calc.min(120mm, room.height * 0.8)
    let scale = calc.min(1.0, room.width / natural.width, tallest / natural.height)
    image(n.data, alt: n.alt, width: natural.width * scale)
  })
  block(breakable: false, {
    if n.anchor [#metadata(none)#label(n.u)]
    block(below: 0.4em, shown)
    text(size: th.table, fill: th.muted, n.caption)
  })
}

#let render(n) = {
  if n.k == "heading" {
    // A heading of the contents list has a label that its line links to.
    if "id" in n [#heading(level: n.level, inline(n.c))#label(n.id)]
    else { heading(level: n.level, inline(n.c)) }
  }
  else if n.k == "par" { par(inline(n.c)) }
  else if n.k == "list" {
    let items = n.items.map(item => item.map(render).join())
    if n.ordered { enum(tight: n.tight, ..items) } else { list(tight: n.tight, ..items) }
  }
  else if n.k == "code" {
    block(
      width: 100%,
      fill: th.fill,
      inset: 8pt,
      radius: if lay.tables in ("open", "grid") { 0pt } else { 3pt },
      stroke: if lay.tables in ("open", "grid") { 0.5pt + th.line },
      raw(n.t, block: true, lang: if n.lang == "" { none } else { n.lang }),
    )
  }
  else if n.k == "note" {
    block(width: 100%, fill: th.fill, stroke: (left: 3pt + th.accent), inset: 8pt, n.blocks.map(render).join())
  }
  else if n.k == "image" { picture(n) }
  else if n.k == "block" { formula(n.f, true) }
  else if n.k == "table" { if "signers" in n { signature-blocks(n) } else { data-table(n) } }
}

// Colour to the edges of the page, behind a title that can still break.
#let flood = (left: th.margin.left, right: th.margin.right, top: th.margin.top, bottom: 14pt)

// A title in the background colour, on a block of the accent colour.
#let on-accent(body) = {
  show title: set text(fill: th.background)
  show title: set block(below: 0pt)
  body
}

#let plain-opening() = {
  title(d.shown)
  facts(d.meta)
  // A form of facts is already a box; another line under it says nothing.
  if lay.facts != "form" { line(length: 100%, stroke: 1pt + th.accent) } else { v(0.4em) }
}

// The title at the left and the facts beside it, if every word fits its column.
#let side-opening() = context {
  let room = page.width - sides
  let aside = 0.34 * room
  let head(w) = text(font: (d.display, d.mono), size: th.title, weight: "bold", w)
  let fits = widest((d.shown,), head) <= room - 8mm - aside and widest(d.meta.flatten(), w => text(size: th.table, w)) <= aside - 5mm
  if fits {
    grid(
      columns: (1fr, 34%),
      column-gutter: 8mm,
      title(d.shown),
      grid.cell(stroke: (left: 2pt + th.accent), inset: (left: 5mm, y: 1mm), {
        set text(size: th.table)
        stacked(d.meta)
      }),
    )
    v(1.6em)
  } else { plain-opening() }
}

#let opening() = {
  if lay.title == "band" {
    block(width: 100%, fill: th.accent, outset: flood, below: 3.6em, on-accent(title(d.shown)))
    facts(d.meta)
    v(0.6em)
  } else if lay.title == "centered" {
    { show title: set align(center); title(d.shown) }
    block(width: 100%, height: 3.2pt, stroke: (top: 2pt + th.accent, bottom: 0.6pt + th.accent))
    facts(d.meta)
    v(0.6em)
  } else if lay.title == "side" {
    side-opening()
  } else if lay.title == "cover" {
    context {
      let tall = measure(block(width: page.width - sides, title(d.shown))).height
      let low = page.height * 0.45
      block(
        width: 100%,
        height: if tall < low { low } else { auto },
        fill: th.accent,
        outset: flood,
        below: 4.4em,
        on-accent(if tall < low { align(bottom, title(d.shown)) } else { title(d.shown) }),
      )
    }
    facts(d.meta)
    pagebreak(weak: true)
  } else { plain-opening() }
}

// Paragraphs and lists move in, so that the main headings stand out to the left.
// A lower heading that leads straight into a table, code or a picture stands at
// the left with it.
#let placed(n, left: false) = {
  if lay.headings == "hanging" and n.k in ("par", "list", "note") {
    let gap = th.leading + 0.6em
    block(width: 100%, inset: (left: 20%), above: gap, below: gap, render(n))
  } else if left {
    show heading: set block(inset: 0pt)
    render(n)
  } else { render(n) }
}

// True for each heading that stands at the left.
#let lefts(blocks) = {
  let out = ()
  let wide = false
  for n in blocks.rev() {
    if n.k != "heading" { wide = n.k in ("table", "code", "image", "block") }
    out.push(wide and n.k == "heading" and lay.headings == "hanging")
  }
  out.rev()
}

// A wide table may get a page of its own. The headings right before it go with
// it.
#let flow(blocks) = {
  let headings = ()
  for (n, left) in blocks.zip(lefts(blocks)) {
    if n.k == "heading" { headings.push(placed(n, left: left)) }
    else {
      let lead = headings.join()
      headings = ()
      if n.k == "table" and "signers" in n { signature-blocks(n, lead: lead) }
      else if n.k == "table" { data-table(n, lead: lead) }
      else { lead; placed(n) }
    }
  }
  headings.join()
}

// The list of headings, after the facts. The body starts on a new page.
#let contents(c) = {
  heading(level: 1, outlined: false, bookmarked: false, c.title)
  {
    show underline: it => it.body
    show link: set text(fill: th.text)
    grid(
      columns: (1fr, auto),
      column-gutter: 1em,
      row-gutter: 0.55em,
      ..c.lines.map(l => {
        let line = link(label(l.id), inline(l.c))
        (
          grid.cell(inset: (left: l.level * 1.2em), if l.level == 0 { strong(line) } else { line }),
          grid.cell(align: bottom + right, context str(counter(page).at(label(l.id)).first())),
        )
      }).flatten(),
    )
  }
  pagebreak(weak: true)
}

#if d.kind == "document" {
  opening()
  if "contents" in d { contents(d.contents) }
  if lay.wide == "turn" { flow(d.blocks) } else { d.blocks.zip(lefts(d.blocks)).map(((n, left)) => placed(n, left: left)).join() }
} else {
  title(d.shown)
  d.intro.map(t => par(t)).join()
  if d.head.len() > 0 { data-table(d) }
  if d.facts.len() > 0 {
    set text(size: th.table)
    pairs(d.facts)
  }
  d.notes.map(t => par(text(fill: th.muted, t))).join()
}
