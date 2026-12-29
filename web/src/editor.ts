/** The editor: `.tegas` text with live checks, safe fixes, preview and export. */
import list from "../../conformance/samples/samples.json";
import { checkDelay, placed } from "./editing.ts";
import type { Key } from "./i18n.ts";
import { previewHost } from "./preview.ts";
import { styleView } from "./styles.ts";
import { templateTitle } from "./templates.ts";
import { alertBox, button, engineText, english, field, fileInput, frame, h, lang, save, setTitle, t, why } from "./ui.ts";
import { core, engine, ENGINE_MB, type Tegas } from "./wasm.ts";

interface Diagnostic {
  code: string;
  severity: "error" | "warning";
  line: number;
  column: number;
  fix: "safe" | "meaning";
  message: string;
}

interface Block {
  id: string;
  title: string;
  line: number;
  formats: string[];
}

interface Check {
  diagnostics: Diagnostic[];
  blocks: Block[];
  errors: number;
  /** The paths of the files that the document names. */
  files: string[];
}

/** The sample documents of the repository, one for each type and language. */
const samples = import.meta.glob("../../conformance/samples/*.tegas", {
  query: "?raw",
  import: "default",
}) as Record<string, () => Promise<string>>;

/** Made-up files for the samples that name some, so that they start clean. */
const exampleFiles = import.meta.glob("./examples/**/*", {
  query: "?url",
  import: "default",
}) as Record<string, () => Promise<string>>;

async function examplesOf(sample: string): Promise<[string, Uint8Array][]> {
  const names = list.find((s) => s.file === sample)?.attachments ?? [];
  return Promise.all(
    names.map(async (name): Promise<[string, Uint8Array]> => {
      const answer = await fetch(await exampleFiles[`./examples/${name}`]!());
      if (!answer.ok) throw new Error(`${name}: HTTP ${answer.status}`);
      return [name, new Uint8Array(await answer.arrayBuffer())];
    }),
  );
}

const extensions: Record<string, string> = {
  pdf: "pdf",
  docx: "docx",
  md: "md",
  latex: "tex",
  csv: "csv",
  xlsx: "xlsx",
  json: "json",
  yaml: "yaml",
  toml: "toml",
  env: "env",
  properties: "properties",
  openapi: "openapi.json",
  "openapi-yaml": "openapi.yaml",
  "json-schema": "schema.json",
  proto: "proto",
  compose: "compose.yaml",
  kubernetes: "k8s.yaml",
};

const formatName: Record<string, string> = {
  pdf: "PDF",
  docx: "Word",
  md: "Markdown",
  latex: "LaTeX",
  csv: "CSV",
  xlsx: "Excel",
  json: "JSON",
  yaml: "YAML",
  toml: "TOML",
  env: "env",
  properties: "properties",
  openapi: "OpenAPI (JSON)",
  "openapi-yaml": "OpenAPI (YAML)",
  "json-schema": "JSON Schema",
  proto: "proto",
  compose: "Docker Compose",
  kubernetes: "Kubernetes",
};

const blockKind: Record<string, Key> = {
  table: "blockTable",
  record: "blockRecord",
  operation: "blockOperation",
  data: "blockData",
  document: "blockDocument",
};

const state = {
  text: "",
  saved: "",
  name: "document.tegas",
  readOnly: false,
  files: new Map<string, Uint8Array>(),
  /** The names in `files` that came with a template, not from the user. */
  examples: new Set<string>(),
  /** The choice of the template that the first visit shows, or "". */
  example: "",
  /** A PDF is being made. */
  making: false,
  tab: "preview" as "problems" | "preview" | "style" | "export",
  /** Kept when the panel is drawn again after a check. */
  block: "",
  format: "",
};

let main: HTMLElement;

function names(): string {
  return [...state.files.keys()].join("\n");
}

/** A module that knows the attached profile files, named `name@version.json`.
 * The other files are not copied for this. */
function withProfiles<T>(tegas: Tegas, use: (made: InstanceType<Tegas["Preview"]>) => T): T {
  const made = new tegas.Preview();
  try {
    for (const [name, bytes] of state.files) if (/^[^/]+@[^/]+\.json$/.test(name)) made.attach(name, bytes.slice());
    return use(made);
  } finally {
    made.free();
  }
}

/** What to say for a profile that is not known: its file can be added. */
function addProfile(d: Diagnostic): string {
  const id = d.code === "T2001" && !state.readOnly ? /`([^`]+)`/.exec(d.message)?.[1] : undefined;
  return id ? t("addProfile", { id }) : "";
}

/** A message of the engine, one paragraph for each line. */
function notMade(error: unknown): HTMLElement {
  return alertBox("bad", ...why(error).split("\n").map((line) => h("p", {}, engineText(line))));
}

/** Gives the attached files the folders that the text names. */
function place(tegas: Tegas): void {
  const { files } = JSON.parse(tegas.check(new TextEncoder().encode(state.text), names())) as Check;
  const before = state.files;
  state.files = placed(before, files);
  // A file of the user that took the path of an example is not one.
  for (const name of state.examples) if (state.files.get(name) !== before.get(name)) state.examples.delete(name);
}

async function openFile(file: File): Promise<void> {
  const bytes = new Uint8Array(await file.arrayBuffer());
  if (/\.tegasx$/i.test(file.name)) {
    const tegas = await core();
    state.text = new TextDecoder().decode(tegas.sealed_file(bytes, "document.tegas"));
    state.files = new Map(
      (JSON.parse(tegas.open(bytes)) as { attachments: { name: string }[] }).attachments.map((a) => [
        a.name,
        tegas.sealed_file(bytes, `attachments/${a.name}`),
      ]),
    );
    state.examples.clear();
    state.readOnly = true;
    state.name = file.name.replace(/x$/i, "");
  } else {
    // An own document must not pass with a file that the user never chose.
    for (const name of state.examples) state.files.delete(name);
    state.examples.clear();
    state.text = new TextDecoder().decode(bytes);
    state.readOnly = false;
    state.name = file.name;
    place(await core());
  }
  state.example = "";
  state.saved = state.text;
}

function mayReplace(): boolean {
  return state.readOnly || state.text === state.saved || confirm(t("discard"));
}

/** `focus` is the control to go back to when the editor is drawn again. */
function draw(tegas: Tegas, focus?: "text" | "open" | "attach"): void {
  setTitle(t("editorTitle"));
  const messages = h("p", { role: "alert" });
  const gutter = h("div", { class: "gutter", "aria-hidden": "true" });
  const beside = h("div", { class: "beside", "aria-hidden": "true" });
  const area = h("textarea", {
    "aria-label": t("source"),
    spellcheck: "false",
    autocapitalize: "off",
    autocomplete: "off",
    wrap: "off",
    readonly: state.readOnly,
  });
  area.value = state.text;
  // A file is read from its start.
  area.setSelectionRange(0, 0);
  const summary = h("p", { role: "status" });
  const panel = h("div", { role: "tabpanel", id: "panel" });
  // The focused button goes away when the fixes are in.
  let fixed = false;
  const fix = button(t("safeFix"), "secondary", () => {
    fixed = true;
    try {
      replace(tegas.format(new TextEncoder().encode(area.value)));
    } catch (error) {
      messages.replaceChildren(english(why(error)));
    }
  });
  let result: Check = { diagnostics: [], blocks: [], errors: 0, files: [] };
  // Kept when the panel is drawn again, so that a PDF still has its place to speak.
  const pdfStatus = h("div", { role: "status" });
  /** How long the last check took, in ms. */
  let took = 0;

  /** Puts a new text in the field. The browser may drop its own undo history. */
  function replace(text: string): void {
    area.value = text;
    changed();
  }

  function goTo(line: number, column: number): void {
    const lines = area.value.split("\n");
    const start = lines.slice(0, line - 1).reduce((n, l) => n + l.length + 1, 0) + column - 1;
    area.focus();
    area.setSelectionRange(start, start);
    area.scrollTop = Math.max(0, (line - 4) * 22);
  }

  function lines(): void {
    const first = new Map<number, Diagnostic>();
    for (const d of result.diagnostics) {
      if (!first.has(d.line) || d.severity === "error") first.set(d.line, d);
    }
    const count = area.value.split("\n").length;
    const numbers: Node[] = [];
    const notes: Node[] = [];
    for (let line = 1; line <= count; line += 1) {
      const d = first.get(line);
      // A letter as well as a colour.
      const mark = d ? (d.severity === "error" ? "E " : "W ") : "";
      numbers.push(h("div", d ? { class: d.severity } : {}, mark + line));
      notes.push(h("div", d ? { class: d.severity, title: d.message, lang: "en" } : {}, d?.message ?? ""));
    }
    // Room for the horizontal scroll bar of the text.
    numbers.push(h("div", {}), h("div", {}));
    notes.push(h("div", {}), h("div", {}));
    gutter.replaceChildren(...numbers);
    beside.replaceChildren(...notes);
    // Without notes the text has the whole width.
    beside.hidden = first.size === 0;
    scroll();
  }

  function scroll(): void {
    gutter.scrollTop = beside.scrollTop = area.scrollTop;
  }

  function problems(): Node[] {
    if (!result.diagnostics.length) return [h("p", {}, t("noProblems"))];
    return [
      h(
        "ul",
        { class: "problems" },
        ...result.diagnostics.slice(0, 200).map((d) =>
          h(
            "li",
            { class: d.severity },
            h(
              "button",
              { type: "button", class: "jump", click: () => goTo(d.line, d.column) },
              h("b", {}, `${t(d.severity)} ${d.code}`),
              ` · ${t("line", { line: d.line })}: `,
              english(d.message),
              addProfile(d) ? ` ${addProfile(d)}` : "",
            ),
          ),
        ),
      ),
      h("p", { class: "hint" }, t("englishNote")),
    ];
  }

  function preview(): Node[] {
    if (result.errors) return [h("p", {}, t("previewNeedsNoErrors"))];
    try {
      const made = new tegas.Preview();
      for (const [name, bytes] of state.files) made.attach(name, bytes.slice());
      const source = new TextEncoder().encode(area.value);
      const html = made.html(source);
      const leftOut = made.left_out(source);
      made.free();
      return [previewHost(html, t("tabPreview"), leftOut)];
    } catch (error) {
      return [alertBox("bad", h("p", {}, english(why(error))))];
    }
  }

  /** The PDF engine is large, so it is loaded only when a PDF is asked for. */
  async function makePdf(control: HTMLElement): Promise<void> {
    if (state.making) return;
    state.making = true;
    control.setAttribute("aria-disabled", "true");
    const source = new TextEncoder().encode(area.value);
    const files = [...state.files];
    const name = `${state.name.replace(/\.tegas$/i, "")}.pdf`;
    pdfStatus.replaceChildren(h("p", {}, t("engineLoading", { size: ENGINE_MB })));
    try {
      const large = await engine();
      pdfStatus.replaceChildren(h("p", {}, t("working")));
      // The page stands still while the engine runs, so the text is shown first.
      await new Promise((done) => setTimeout(done, 50));
      const made = new large.Preview();
      let bytes: Uint8Array;
      try {
        for (const [file, content] of files) made.attach(file, content.slice());
        bytes = made.document(source, "pdf");
      } finally {
        // A module that stopped cannot free anything.
        try {
          made.free();
        } catch {
          // The first error is the one to tell.
        }
      }
      save(name, bytes, "application/pdf");
      pdfStatus.replaceChildren();
    } catch (error) {
      const memory = error instanceof WebAssembly.RuntimeError || error instanceof RangeError;
      pdfStatus.replaceChildren(memory ? alertBox("bad", h("p", {}, t("pdfMemory"))) : notMade(error));
    } finally {
      state.making = false;
      // The panel may have been drawn again.
      control.removeAttribute("aria-disabled");
      panel.querySelector("#export-run")?.removeAttribute("aria-disabled");
    }
  }

  function exporter(): Node[] {
    if (result.errors) return [h("p", {}, t("exportNeedsNoErrors"))];
    // The ids are kept, so that a new panel can give the focus back.
    const block = h("select", { id: "export-block" });
    for (const b of result.blocks) {
      block.append(h("option", { value: b.id }, `${t(blockKind[b.id.split(":")[0]!]!)}: ${b.title}`));
    }
    if (result.blocks.some((b) => b.id === state.block)) block.value = state.block;
    const format = h("select", { id: "export-format" });
    const formats = () => {
      state.block = block.value;
      const chosen = result.blocks.find((b) => b.id === block.value)!;
      format.replaceChildren(...chosen.formats.map((f) => h("option", { value: f }, formatName[f] ?? f)));
      if (chosen.formats.includes(state.format)) format.value = state.format;
    };
    block.addEventListener("change", formats);
    format.addEventListener("change", () => (state.format = format.value));
    formats();
    const output = h("div", {});
    const run = (allow: string) => {
      output.replaceChildren();
      if (!state.making) pdfStatus.replaceChildren();
      if (block.value === "document:" && format.value === "pdf") return void makePdf(go);
      try {
        const source = new TextEncoder().encode(area.value);
        if (block.value === "document:") {
          const made = new tegas.Preview();
          let bytes: Uint8Array;
          try {
            for (const [name, file] of state.files) made.attach(name, file.slice());
            bytes = made.document(source, format.value);
          } finally {
            made.free();
          }
          // LaTeX with pictures is a zip.
          const zip = format.value === "latex" && bytes[0] === 0x50 && bytes[1] === 0x4b;
          save(`${state.name.replace(/\.tegas$/i, "")}.${zip ? "zip" : extensions[format.value]}`, bytes);
          return;
        }
        const bytes = withProfiles(tegas, (made) => made.export_block(source, names(), block.value, format.value, allow));
        const stem = block.value.split(":")[1]!;
        const base = block.value.startsWith("table:") ? `table-${Number(stem) + 1}` : stem;
        save(`${base}.${extensions[format.value]}`, bytes);
      } catch (error) {
        if (block.value === "document:") return void output.replaceChildren(notMade(error));
        const text = why(error);
        const loss = /allow `([a-z-]+)`/.exec(text)?.[1];
        output.replaceChildren(
          alertBox("bad", h("p", {}, english(text)), h("p", { class: "hint" }, t("englishNote")), loss ? button(t("exportAnyway"), "secondary", () => run(`${allow}\n${loss}`)) : null),
        );
      }
    };
    const go = button(t("export"), "secondary", () => run(""), { id: "export-run" });
    if (state.making) go.setAttribute("aria-disabled", "true");
    return [field(t("block"), block), field(t("format"), format), go, pdfStatus, output];
  }

  // Made when the tab is first opened, so that the pictures are loaded only then.
  let style: ReturnType<typeof styleView> | undefined;

  const order = ["problems", "preview", "style", "export"] as const;
  const labels = { problems: "tabProblems", preview: "tabPreview", style: "tabStyle", export: "tabExport" } as const;
  const tabs = order.map((name) => {
    const label: Key = labels[name];
    const tab = h("button", { type: "button", role: "tab", id: `tab-${name}`, "aria-controls": "panel" }, t(label));
    tab.addEventListener("click", () => {
      state.tab = name;
      show();
    });
    return tab;
  });
  const tablist = h("div", { class: "tabs", role: "tablist" }, ...tabs);
  tablist.addEventListener("keydown", (event) => {
    const at = order.indexOf(state.tab);
    const count = order.length;
    const to = { ArrowRight: (at + 1) % count, ArrowLeft: (at + count - 1) % count, Home: 0, End: count - 1 }[event.key];
    if (to === undefined) return;
    event.preventDefault();
    state.tab = order[to]!;
    show();
    tabs[order.indexOf(state.tab)]!.focus();
  });

  function show(): void {
    order.forEach((name, i) => {
      tabs[i]!.setAttribute("aria-selected", String(name === state.tab));
      tabs[i]!.tabIndex = name === state.tab ? 0 : -1;
    });
    panel.setAttribute("aria-labelledby", `tab-${state.tab}`);
    // The preview is made again after each change, and stays where it was read.
    const read = panel.querySelector(".preview")?.scrollTop ?? 0;
    if (state.tab === "style") {
      style ??= styleView(tegas, { text: () => area.value, replace, readOnly: state.readOnly, preview });
      // Not made again, so that the chosen card keeps the focus.
      if (style.root.parentNode !== panel) panel.replaceChildren(style.root);
      style.update();
    } else {
      panel.replaceChildren(...(state.tab === "problems" ? problems() : state.tab === "preview" ? preview() : exporter()));
      const shown = panel.querySelector(".preview");
      if (shown) shown.scrollTop = read;
    }
    // A panel of text only is still a stop for the keyboard.
    if (panel.querySelector("button, select, [tabindex]")) panel.removeAttribute("tabindex");
    else panel.tabIndex = 0;
  }

  function check(): void {
    const from = performance.now();
    if (!state.making) pdfStatus.replaceChildren();
    const source = new TextEncoder().encode(area.value);
    result = JSON.parse(withProfiles(tegas, (made) => made.check(source, names()))) as Check;
    const warnings = result.diagnostics.length - result.errors;
    const counts = result.diagnostics.length
      ? t("problemCount", { errors: result.errors, warnings })
      : t("noProblems");
    // Said here, so that it is read aloud and seen on every tab.
    const unknown = result.diagnostics.map(addProfile).find(Boolean);
    const said = unknown ? `${counts} ${unknown}` : counts;
    // Writing the same text again would be read aloud again.
    if (summary.textContent !== said) summary.textContent = said;
    const count = result.diagnostics.length;
    tabs[0]!.replaceChildren(t("tabProblems"), ...(count ? [" ", h("span", { class: "count" }, String(count))] : []));
    area.lang = /^---\n(?:(?!---).*\n)*?lang:\s*([A-Za-z-]+)/.exec(area.value)?.[1] ?? "";
    const inPanel = panel !== document.activeElement && panel.contains(document.activeElement);
    const held = inPanel ? document.activeElement!.id : "";
    const onPreview = state.tab === "preview" && inPanel && document.activeElement!.classList.contains("preview");
    fix.disabled = state.readOnly || !result.diagnostics.some((d) => d.fix === "safe");
    // Filled only when there is something to fix.
    fix.classList.toggle("primary", !fix.disabled);
    fix.classList.toggle("secondary", fix.disabled);
    lines();
    style?.checked();
    show();
    const again = held ? panel.querySelector<HTMLElement>(`#${held}`) : null;
    // The preview was made again. With errors there is none, and the panel takes the focus.
    if (onPreview) (panel.querySelector<HTMLElement>(".preview") ?? panel).focus({ preventScroll: true });
    // A focus that is still in the panel is left alone.
    else if (fixed || (inPanel && !panel.contains(document.activeElement))) {
      (again ?? panel.querySelector<HTMLElement>(".jump") ?? area).focus();
    }
    fixed = false;
    took = performance.now() - from;
  }

  let timer = 0;
  function changed(): void {
    state.text = area.value;
    messages.textContent = "";
    clearTimeout(timer);
    timer = window.setTimeout(check, checkDelay(took));
  }
  area.addEventListener("input", changed);
  area.addEventListener("scroll", scroll);

  const template = h("select", {});
  template.append(h("option", { value: "" }, t("chooseTemplate")));
  const titled = Object.keys(samples).map((path) => [templateTitle(path.split("/").pop()!, lang), path] as const);
  for (const [title, path] of titled.sort((a, b) => a[0].localeCompare(b[0], lang))) {
    template.append(h("option", { value: path }, title));
  }
  template.value = state.example;
  // A button, not the change of the list: arrow keys change a closed list.
  const load = button(t("loadTemplate"), "secondary", () => {
    const path = template.value;
    if (!path || !mayReplace()) return void (template.value = "");
    const name = path.split("/").pop()!;
    Promise.all([samples[path]!(), examplesOf(name)]).then(
      ([text, files]) => {
        Object.assign(state, { text, saved: text, readOnly: false, name, example: "" });
        state.files = new Map(files);
        state.examples = new Set(state.files.keys());
        draw(tegas, "text");
      },
      (error) => messages.replaceChildren(engineText(why(error))),
    );
  });
  const open = fileInput(".tegas,.tegasx", ([file]) => {
    if (!mayReplace()) return;
    openFile(file!).then(
      () => draw(tegas, "open"),
      (error) => messages.replaceChildren(engineText(why(error))),
    );
  });
  const attachAll = (files: File[]) => {
    // Many large files take a while to read. The old counts are not true then.
    summary.textContent = t("working");
    void Promise.all(
      files.map(async (f) => {
        state.files.set(f.name, new Uint8Array(await f.arrayBuffer()));
        state.examples.delete(f.name);
      }),
    ).then(
      () => {
        place(tegas);
        draw(tegas, "attach");
      },
      (error) => {
        check();
        messages.replaceChildren(engineText(why(error)));
      },
    );
  };
  const attach = fileInput("", attachAll, true);
  attach.disabled = state.readOnly;
  // Under the line of controls, so that a long list of names moves none of them.
  const attached = state.files.size
    ? h("p", { class: "hint", id: "attached" }, t("attached", { names: [...state.files.keys()].join(", ") }))
    : null;
  if (attached) attach.setAttribute("aria-describedby", attached.id);

  // Files dropped beside a file field are attached. A field takes its own drop,
  // and dragged text is left to the browser.
  const drop = (event: DragEvent) => {
    const data = event.dataTransfer;
    if (!data?.types.includes("Files")) return;
    if (event.target instanceof HTMLInputElement && event.target.type === "file" && !event.target.disabled) return;
    event.preventDefault();
    if (event.type === "drop" && !state.readOnly && data.files.length) attachAll([...data.files]);
  };

  main.replaceChildren(
    h(
      "div",
      { class: "stack", dragover: (e) => drop(e as DragEvent), drop: (e) => drop(e as DragEvent) },
      h("h1", {}, t("editorTitle")),
      state.readOnly ? alertBox("warn", h("p", {}, t("readOnly"))) : null,
      h(
        "div",
        { class: "toolbar" },
        h("div", { class: "pick" }, field(t("template"), template), load),
        field(t("openFile"), open),
        field(t("attachFiles"), attach),
      ),
      attached,
      h(
        "div",
        { class: "row actions-row" },
        fix,
        button(t("saveText"), "secondary", () => {
          state.saved = area.value;
          save(state.name, area.value, "text/plain");
        }),
        summary,
      ),
      state.example ? h("p", { class: "hint" }, t("exampleDocument")) : null,
      state.examples.size ? h("p", { class: "hint" }, t("exampleFiles")) : null,
      messages,
      h(
        "div",
        { class: "editor-grid" },
        h("div", { class: "code" }, gutter, area, beside),
        h("div", { class: "card" }, tablist, panel),
      ),
    ),
  );
  check();
  if (focus) ({ text: area, open, attach })[focus].focus();
}

/** Puts an example in the empty editor. It opens empty if that fails. */
async function firstVisit(): Promise<void> {
  const path = `../../conformance/samples/quotation-booking-${lang}.tegas`;
  try {
    const text = await samples[path]!();
    // Saved, so that opening an own file asks nothing.
    Object.assign(state, { text, saved: text, name: path.split("/").pop()!, example: path });
  } catch {
    // The editor works without it.
  }
}

let first: Promise<void> | undefined;

frame("editor", (element) => {
  main = element;
  void core().then(
    async (tegas) => {
      await (first ??= firstVisit());
      draw(tegas);
    },
    (error) => main.replaceChildren(alertBox("bad", h("p", {}, engineText(why(error))))),
  );
});

window.addEventListener("beforeunload", (event) => {
  if (!state.readOnly && state.text !== state.saved) event.preventDefault();
});
