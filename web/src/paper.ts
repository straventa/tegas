/** The page that compares a scan of a printed paper with its original. */
import { lists, refreshKeys } from "./lists.ts";
import { compare, Stopped, type Page, type Progress, type Result } from "./paper-run.ts";
import { kindWords, resultWords, unreadWords, verdict, type Verdict } from "./paper-words.ts";
import type { Key } from "./i18n.ts";
import { alertBox, button, english, field, fileInput, frame, h, save, setTitle, t, why } from "./ui.ts";
import { ENGINE_MB, core } from "./wasm.ts";

interface Box {
  kind: string;
  x: number;
  y: number;
  width: number;
  height: number;
}

interface Entry {
  file: string;
  "page-in-file": number;
  page: number | null;
  result: string;
  "identity-checked"?: boolean;
  /** 0 or absent on a page that was not compared. */
  "edge-mm"?: number;
  "boxes-mm": Box[];
}

interface Report {
  "exit-code": number;
  original: string;
  "original-pdf": string;
  "pages-of-original": number;
  "pages-left-out": number[];
  missing: number[];
  repeated: number[];
}

type Signatures = Record<"signed" | "required" | "confirmed" | "logins" | "failed", number>;

interface Shown {
  report: Report;
  text: string;
  pages: { entry: Entry; page: Page; address: string | null }[];
  signatures: Signatures | null;
  failures: Node[];
}

/** The pixels of one millimetre in a marked picture (150 dpi). */
const PICTURE_MM = 150 / 25.4;

let original: File | undefined;
let scans: File[] = [];
let asked = "";
let running: { stop: () => void } | undefined;
let shown: Shown | undefined;
let message: { kind: "bad" | "info"; text: () => (Node | string)[] } | undefined;
let progress: (() => string) | undefined;
let main: HTMLElement;

// Made once, so that a screen reader hears its text change.
const status = h("p", { role: "status", class: "status" });

function setProgress(text: (() => string) | undefined): void {
  progress = text;
  status.textContent = text?.() ?? "";
}

function forget(): void {
  for (const page of shown?.pages ?? []) if (page.address) URL.revokeObjectURL(page.address);
  shown = undefined;
  message = undefined;
  setProgress(undefined);
}

/** A change of the inputs: what was shown or is running is not about them. */
function changed(): void {
  running?.stop();
  running = undefined;
  forget();
  draw();
}

const OPEN_ERRORS: Record<string, Key> = {
  changed: "paperChanged",
  "not-from-source": "paperNotFromSource",
  codes: "paperCodes",
  unreadable: "paperUnreadable",
  "original-encrypted": "paperOriginalEncrypted",
  "original-filter": "paperOriginalFilter",
  "not-sealed": "paperNotSealed",
};

function openError(error: unknown): (Node | string)[] {
  const raw = error instanceof Error ? error.message : String(error);
  let code = "";
  try {
    code = String((JSON.parse(raw) as { code?: unknown }).code);
  } catch {
    // Not JSON.
  }
  const key = Object.hasOwn(OPEN_ERRORS, code) ? OPEN_ERRORS[code]! : "paperFailed";
  return [t(key), " ", h("small", { class: "detail" }, `${t("detail")}: `, english(why(error)))];
}

/** The trusted logins and their keys, as the signing page has them: `verify` of
 * a sealed file counts its logins with them. */
async function loginLists(file: Uint8Array) {
  const none = { trusted: "", keys: "", failures: [] as Node[] };
  if (new TextDecoder().decode(file.subarray(0, 5)) === "%PDF-") return none;
  try {
    const tegas = await core();
    const opened = JSON.parse(tegas.open(file)) as { author: { provider: string }; signers: { provider: string }[] };
    const { trusted, failures } = await lists();
    const found = await refreshKeys([opened.author, ...opened.signers].map((p) => p.provider));
    return { trusted, keys: found.keys, failures: [...failures, ...found.failures] };
  } catch {
    // What is not a sealed file is said by the comparison.
    return none;
  }
}

/** The counts in the answer of `verify`, to say in the language of the page. */
function signatures(verify: string): Signatures {
  const found = JSON.parse(verify) as Signatures & { "logins-confirmed": number; "exit-code": number };
  const { signed, required, logins } = found;
  return { signed, required, logins, confirmed: found["logins-confirmed"], failed: found["exit-code"] === 1 ? 1 : 0 };
}

async function start(): Promise<void> {
  if (running) return;
  forget();
  if (!original || !scans.length) {
    message = { kind: "bad", text: () => [t("paperChoose")] };
    return draw();
  }
  let stopped = false;
  const mine: { stop: () => void } = { stop: () => void (stopped = true) };
  running = mine;
  setProgress(() => t("paperReading"));
  draw();
  try {
    const bytes = new Uint8Array(await original.arrayBuffer());
    const logins = await loginLists(bytes);
    if (stopped) return;
    const input = {
      original: { name: original.name, bytes },
      scans,
      asked: /^[1-9]\d{0,3}$/.test(asked.trim()) ? Number(asked) : null,
      trusted: logins.trusted,
      keys: logins.keys,
      tooOld: t("unpackOld"),
    };
    const run = compare(input, (p: Progress) => {
      if (running !== mine) return;
      setProgress(() =>
        p.step === "page"
          ? t("paperPageProgress", { page: p.page, pages: p.total })
          : p.engine
            ? t("engineLoading", { size: ENGINE_MB })
            : t("paperReading"),
      );
    });
    mine.stop = run.stop;
    const result: Result = await run.done;
    if (running !== mine) return;
    const report = JSON.parse(result.report) as Report;
    shown = {
      report,
      text: result.report,
      signatures: result.verify === null ? null : signatures(result.verify),
      failures: logins.failures,
      pages: result.pages.map((page) => ({
        entry: JSON.parse(page.entry) as Entry,
        page,
        address: page.picture
          ? URL.createObjectURL(new Blob([page.picture.bytes as BlobPart], { type: "image/png" }))
          : null,
      })),
    };
    running = undefined;
    setProgress(() => t("paperDone", { result: t(VERDICTS[verdictOf(shown!)].key) }));
    draw();
    const heading = main.querySelector<HTMLElement>("#result");
    heading?.focus({ preventScroll: true });
    heading?.scrollIntoView({ block: "start" });
  } catch (error) {
    if (running !== mine) return;
    running = undefined;
    setProgress(undefined);
    if (!(error instanceof Stopped)) {
      const nodes = () => openError(error);
      message = { kind: "bad", text: nodes };
    }
    draw();
  }
}

function stop(): void {
  running?.stop();
  running = undefined;
  setProgress(undefined);
  message = { kind: "info", text: () => [t("paperStopped")] };
  draw();
  main.querySelector<HTMLElement>("#compare")?.focus();
}

/** One shape for each result, so that it does not rest on colour. */
const VERDICTS: Record<Verdict, { key: Key; box: "bad" | "warn" | "info"; icon: string }> = {
  differs: { key: "paperDiffers", box: "bad", icon: "M8 3h8l5 5v8l-5 5H8l-5-5V8zM9 9l6 6M15 9l-6 6" },
  look: { key: "paperLook", box: "warn", icon: "M12 4 22 20H2zM12 10v4M12 17v.5" },
  nothing: { key: "paperNothing", box: "info", icon: "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM8 12h8" },
};

function icon(path: string): SVGElement {
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  const line = document.createElementNS("http://www.w3.org/2000/svg", "path");
  for (const [name, value] of Object.entries({ viewBox: "0 0 24 24", "aria-hidden": "true", class: "icon" })) {
    svg.setAttribute(name, value);
  }
  line.setAttribute("d", path);
  svg.append(line);
  return svg;
}

const verdictOf = (s: Shown) => verdict(s.report["exit-code"], s.pages.map((p) => p.entry.result));

const boxWords = (b: Box) =>
  t("paperBox", {
    kind: t(kindWords(b.kind)),
    width: Math.round(b.width),
    height: Math.round(b.height),
    left: Math.round(b.x),
    top: Math.round(b.y),
  });

/** A marked picture that can be made larger, and the list of its boxes. */
function picture(address: string, name: string, boxes: Box[]): HTMLElement[] {
  const image = h("img", { src: address, alt: t("paperPicture", { name }) });
  const mark = h("div", { class: "mark", "aria-hidden": "true", hidden: true });
  const sheet = h("div", { class: "sheet" }, image, mark);
  const view = h("div", { class: "view", tabindex: "0", role: "region", "aria-label": t("paperPicture", { name }) }, sheet);
  let zoom = 1;
  const level = h("span", { class: "level" });
  const set = (next: number) => {
    // What is in the middle stays in the middle, or the chosen place if one is.
    const x = (view.scrollLeft + view.clientWidth / 2) / (view.scrollWidth || 1);
    const y = (view.scrollTop + view.clientHeight / 2) / (view.scrollHeight || 1);
    zoom = Math.min(4, Math.max(1, next));
    sheet.style.width = `${zoom * 100}%`;
    if (mark.hidden) {
      view.scrollTo(x * view.scrollWidth - view.clientWidth / 2, y * view.scrollHeight - view.clientHeight / 2);
    } else show();
    level.textContent = `${zoom * 100}%`;
    out.setAttribute("aria-disabled", String(zoom === 1));
    into.setAttribute("aria-disabled", String(zoom === 4));
  };
  const show = () =>
    view.scrollTo(
      mark.offsetLeft + mark.offsetWidth / 2 - view.clientWidth / 2,
      mark.offsetTop + mark.offsetHeight / 2 - view.clientHeight / 2,
    );
  const out = button(t("paperZoomOut"), "secondary", () => set(zoom - 1));
  const into = button(t("paperZoomIn"), "secondary", () => set(zoom + 1));
  set(1);

  const go = (box: Box, chosen: HTMLButtonElement) => {
    const width = image.naturalWidth / PICTURE_MM;
    const height = image.naturalHeight / PICTURE_MM;
    mark.hidden = false;
    Object.assign(mark.style, {
      left: `${(box.x / width) * 100}%`,
      top: `${(box.y / height) * 100}%`,
      width: `${(box.width / width) * 100}%`,
      height: `${(box.height / height) * 100}%`,
    });
    set(Math.max(zoom, 3));
    for (const other of chosen.closest("ul")!.querySelectorAll("button")) other.removeAttribute("aria-current");
    chosen.setAttribute("aria-current", "true");
    view.focus({ preventScroll: true });
    view.scrollIntoView({ block: "nearest" });
    show();
  };
  const list = h(
    "ul",
    { class: "boxes" },
    ...boxes.map((box) => {
      const item: HTMLButtonElement = button(boxWords(box), "quiet", () => go(box, item));
      return h("li", {}, item);
    }),
  );
  return [
    h("div", { class: "row" }, out, into, level),
    view,
    boxes.length ? h("h3", {}, t("paperBoxes", { count: boxes.length })) : h("p", {}, t("paperNoBoxes")),
    boxes.length ? list : h("span", {}),
  ];
}

function pageSection({ entry, page, address }: Shown["pages"][number], pages: number, several: boolean): HTMLElement {
  const from = several ? t("paperFrom", { file: entry.file, page: entry["page-in-file"] }) : entry.file;
  const help = page.error === null ? null : unreadWords(page.error);
  const edge = entry["edge-mm"] ?? 0;
  const title = entry.page === null ? from : t("page", { page: entry.page, pages });
  return h(
    "section",
    { class: "card paper-page" },
    h("h2", {}, title),
    entry.page === null ? null : h("p", { class: "hint" }, from),
    h("p", { class: "result" }, t(resultWords(entry.result))),
    help ? h("p", {}, t(help)) : null,
    page.error === null ? null : h("p", { class: "hint" }, `${t("detail")}: `, english(why(page.error))),
    edge > 0 ? h("p", {}, t("paperEdge", { mm: edge })) : null,
    edge > 0 && !entry["identity-checked"] ? h("p", {}, t("paperNoIdentity")) : null,
    ...(address && page.picture ? picture(address, title, entry["boxes-mm"]) : []),
    page.picture
      ? h("p", {}, button(t("paperSavePicture", { name: page.picture.name }), "secondary", () => save(page.picture!.name, page.picture!.bytes, "image/png")))
      : null,
  );
}

function results(s: Shown): HTMLElement[] {
  const { report } = s;
  const kind = verdictOf(s);
  const { key, box, icon: path } = VERDICTS[kind];
  const pages = report["pages-of-original"];
  const list = (numbers: number[]) => numbers.join(", ");
  const reasons: string[] = [];
  if (s.pages.some((p) => p.entry.result === "another-document")) reasons.push(t("paperForeignFound"));
  if (report.missing.length) reasons.push(t("paperMissing", { pages: list(report.missing) }));
  if (report.repeated.length) reasons.push(t("paperRepeated", { pages: list(report.repeated) }));
  if (s.pages.some((p) => p.entry.result === "not-read")) reasons.push(t("paperNotRead"));
  if (report["original-pdf"] === "not-checked") reasons.push(t("paperNotChecked"));

  const files = new Map<string, number>();
  for (const { entry } of s.pages) files.set(entry.file, (files.get(entry.file) ?? 0) + 1);
  const source: Key =
    report["original-pdf"] === "made-again" ? "paperMadeAgain" : report["original-pdf"] === "not-checked" ? "paperStored" : "paperNobody";

  const top = h(
    "div",
    { class: `alert ${box} verdict` },
    icon(path),
    h(
      "div",
      {},
      h("h2", { id: "result", tabindex: "-1" }, t(key)),
      ...reasons.map((r) => h("p", {}, r)),
      h("p", {}, t("paperNote")),
      h("p", {}, t("paperKeep")),
    ),
  );
  return [
    top,
    ...s.failures.map((f) => alertBox("warn", h("p", {}, f))),
    h(
      "div",
      {},
      h("p", {}, t(source, { file: report.original })),
      s.signatures
        ? h("p", {}, t(s.signatures.failed ? "paperSignaturesFail" : "paperSignatures", s.signatures))
        : null,
      report["pages-left-out"].length ? h("p", {}, t("paperLeftOut", { pages: list(report["pages-left-out"]) })) : null,
      h("p", {}, button(t("paperSaveReport"), "secondary", () => save("report.json", s.text, "application/json"))),
    ),
    ...s.pages.map((p) => pageSection(p, pages, files.get(p.entry.file)! > 1)),
    ...report.missing.map((n) =>
      h("section", { class: "card" }, h("h2", {}, t("page", { page: n, pages })), h("p", { class: "result" }, t("paperPageMissing"))),
    ),
  ];
}

function draw(): void {
  setTitle(t("paperTitle"));
  const names = (files: File[]) => (files.length ? t("paperChosen", { files: files.map((f) => f.name).join(", ") }) : "");
  const originalInput = fileInput(".tegasx,.pdf", (files) => {
    original = files[0];
    changed();
    main.querySelector<HTMLElement>("#original")!.focus();
  });
  originalInput.id = "original";
  const scanInput = fileInput(
    ".pdf,.png,.jpg,.jpeg,application/pdf,image/png,image/jpeg",
    (files) => {
      scans = files;
      changed();
      main.querySelector<HTMLElement>("#scans")!.focus();
    },
    true,
  );
  scanInput.id = "scans";
  const number = h("input", { id: "first", type: "text", inputmode: "numeric", value: asked, autocomplete: "off" });
  number.addEventListener("input", () => (asked = number.value));
  /** The names of the chosen files stay with their field, not the next one. */
  const chosen = (files: File[], control: HTMLDivElement) => {
    if (files.length) control.append(h("p", { class: "hint" }, names(files)));
    return control;
  };
  const go = button(t("paperCompare"), "primary", () => void start(), { id: "compare" });
  if (running) go.setAttribute("aria-disabled", "true");

  status.textContent = progress?.() ?? "";
  main.replaceChildren(
    h(
      "div",
      { class: "stack" },
      h(
        "div",
        {},
        h("h1", {}, t("paperTitle"), " ", h("span", { class: "tag" }, t("paperPreview"))),
        h("p", {}, t("paperLead")),
        h("p", { class: "note" }, t("paperNote")),
      ),
      h(
        "div",
        { class: "card" },
        chosen(original ? [original] : [], field(t("paperOriginal"), originalInput)),
        chosen(scans, field(t("paperScans"), scanInput, t("paperScansHint"))),
        field(t("paperFirst"), number, t("paperFirstHint")),
        h("div", { class: "row" }, go, running ? button(t("paperStop"), "secondary", stop) : null),
        status,
        message ? alertBox(message.kind, h("p", {}, ...message.text())) : null,
      ),
      ...(shown ? results(shown) : []),
    ),
  );
}

frame("paper", (target) => {
  main = target;
  draw();
});
