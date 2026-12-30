/** The editor, the languages, both themes, the keyboard and the notices. */
import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test, type Page } from "@playwright/test";

import { cli, fits, setText, shot, watch } from "./helpers.ts";
import { root } from "./setup.ts";

let failures: string[];
test.beforeEach(({ context }) => {
  failures = [];
  watch(context, [], failures);
});
test.afterEach(() => expect(failures).toEqual([]));

const source = (page: Page) => page.getByRole("textbox", { name: "Document text" });

/** `name` is the file name of a sample, which is the value of its choice. */
async function loadTemplate(page: Page, name: string): Promise<void> {
  const template = page.getByLabel("Start from a template");
  await template.selectOption(`../../conformance/samples/${name}.tegas`);
  await page.getByRole("button", { name: "Load template" }).click();
  // The editor is drawn again, with an empty choice, when the template is in.
  await expect(template).toHaveValue("");
}

test("without a registration the page says so, in both languages", async ({ page }, info) => {
  await page.goto("/");
  await expect(page.getByText("No login registration is set up on this page.")).toBeVisible();
  await expect(page.getByText("Signatures are previews.")).toBeVisible();
  const by = page.getByRole("link", { name: "An open source project by Straventa" });
  await expect(by).toHaveAttribute("href", "https://straventa.com");
  await page.emulateMedia({ colorScheme: "dark" });
  await fits(page);
  await shot(page, info, "home-no-registration");
  await page.getByLabel("Language").selectOption("id");
  await expect(page.getByText("Halaman ini belum punya pendaftaran login.")).toBeVisible();
  await expect(page.locator("html")).toHaveAttribute("lang", "id");
  await page.getByLabel("Tema").selectOption("light");
  await expect(page.locator("html")).toHaveAttribute("data-theme", "light");
  await fits(page);
  await page.getByLabel("Tema").selectOption("");
  await shot(page, info, "home-id");
  await page.reload();
  await expect(page.locator("html")).toHaveAttribute("lang", "id");
});

test("a wrong company domain is refused before anything is fetched", async ({ page }) => {
  const asked: string[] = [];
  page.on("request", (request) => {
    if (request.url().includes("tegas-company.json")) asked.push(request.url());
  });
  await page.goto("/");
  for (const wrong of ["not a domain", "https://client.example", "client.example/x", "a..b", "localhost", "üñï.example", "javascript:alert(1)"]) {
    await page.getByLabel("Add a company by its web domain").fill(wrong);
    await page.getByRole("button", { name: "Add", exact: true }).click();
    await expect(page.getByRole("alert")).toContainText("Write only the domain, like client.example.");
    await page.getByLabel("Add a company by its web domain").fill("");
  }
  expect(asked).toEqual([]);
});

test("a program file that does not arrive is said in the words of the page", async ({ page }) => {
  await page.route(/\.wasm[^/]*\.gzip/, (route) => route.abort());
  for (const path of ["/", "/editor.html"]) {
    await page.goto(path);
    await expect(page.getByRole("alert")).toContainText("Check the connection and try again.");
    await page.getByLabel("Language").selectOption("id");
    await expect(page.getByRole("alert")).toContainText("Periksa koneksi, lalu coba lagi.");
    await page.getByLabel("Bahasa").selectOption("en");
  }
});

test("a table of a document with attachments exports to Excel", async ({ page }) => {
  await page.goto("/editor.html");
  await loadTemplate(page, "uat-payment-page-en");
  await page.getByRole("tab", { name: "Export" }).click();
  await page.getByLabel("Block").selectOption("table:1");
  await page.getByLabel("Format").selectOption("xlsx");
  const [file] = await Promise.all([
    page.waitForEvent("download"),
    page.getByRole("button", { name: "Export", exact: true }).click(),
  ]);
  expect(file.suggestedFilename()).toBe("table-2.xlsx");
});

test("an in-app browser is told to open Safari or Chrome", async ({ browser }, info) => {
  const context = await browser.newContext({
    viewport: info.project.use.viewport,
    userAgent: "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 Mobile/15E148 Instagram 350.0",
  });
  const page = await context.newPage();
  await page.goto("http://localhost:4173/");
  await page.getByLabel("Open a sealed file (.tegasx)").setInputFiles("../conformance/seal/cases/complete/sealed.tegasx");
  await expect(page.getByText("Open this page in Safari or Chrome")).toBeVisible();
  await context.close();
});

test("the editor checks, fixes, previews and exports", async ({ page }, info) => {
  await page.goto("/editor.html");
  await loadTemplate(page, "api-orders-en");
  await expect(page.getByText("No problems found.").first()).toBeVisible();
  // The preview opens first, and without notes there is no column for them.
  await expect(page.getByRole("tab", { name: "Preview" })).toHaveAttribute("aria-selected", "true");
  await expect(page.locator(".beside")).toBeHidden();

  await source(page).fill((await source(page).inputValue()).replace("---\n\n", "---\n\n\n"));
  await expect(page.getByRole("status")).toContainText("warnings: 1");
  await expect(page.locator(".gutter .warning")).toHaveCount(1);
  await expect(page.getByRole("tab", { name: "Problems" })).toHaveText("Problems 1");
  await expect(page.locator(".beside")).not.toHaveAttribute("hidden");
  await page.getByRole("button", { name: "Apply safe fixes" }).click();
  await expect(page.getByText("No problems found.").first()).toBeVisible();
  await fits(page);
  await shot(page, info, "editor-problems");

  await page.getByRole("tab", { name: "Preview" }).click();
  await expect(page.getByRole("region", { name: "Preview" }).locator("h1")).toBeVisible();
  await shot(page, info, "editor-preview");

  // Arrow keys move between the tabs.
  await page.getByRole("tab", { name: "Preview" }).press("ArrowRight");
  await expect(page.getByRole("tab", { name: "Style" })).toBeFocused();
  await page.getByRole("tab", { name: "Style" }).press("ArrowRight");
  await expect(page.getByRole("tab", { name: "Export" })).toBeFocused();
  const block = page.getByLabel("Block");
  const save = page.getByRole("button", { name: "Export", exact: true });
  const exported = async (option: RegExp, format: string) => {
    const value = await block.locator("option").filter({ hasText: option }).first().getAttribute("value");
    await block.selectOption(value!);
    await page.getByLabel("Format").selectOption(format);
    const [file] = await Promise.all([page.waitForEvent("download"), save.click()]);
    return readFileSync(await file.path());
  };
  expect((await exported(/^Operation:/, "openapi")).toString()).toContain('"openapi": "3.1.0"');
  expect((await exported(/^Record:/, "json-schema")).toString()).toContain("$schema");
  expect((await exported(/^Table:/, "csv")).toString()).toContain("\r\n");
  expect((await exported(/^Table:/, "xlsx")).subarray(0, 2).toString()).toBe("PK");
  expect((await exported(/^Whole document:/, "md")).toString()).toMatch(/^# /);
  expect((await exported(/^Whole document:/, "latex")).toString()).toContain("\\documentclass");
  await fits(page);
  await shot(page, info, "editor-export");

  await source(page).fill("---\nformat: 1\n---\n\n## A\n\n[x]{count}\n");
  await expect(page.locator(".gutter .error").first()).toBeVisible();
  await page.getByRole("tab", { name: "Problems" }).click();
  await page.locator(".problems .jump").last().click();
  await expect(source(page)).toBeFocused();
  await shot(page, info, "editor-errors");
});

test("a config section exports, a loss is named, and a sealed file is read-only", async ({ page }) => {
  await page.goto("/editor.html");
  await loadTemplate(page, "config-aplikasi-id");
  await page.getByRole("tab", { name: "Export" }).click();
  const block = page.getByLabel("Block");
  const config = async () =>
    block.selectOption((await block.locator("option").filter({ hasText: /^Config:/ }).first().getAttribute("value"))!);
  const run = page.getByRole("button", { name: "Export", exact: true });
  await config();
  await page.getByLabel("Format").selectOption("yaml");
  await run.click();
  // YAML cannot say a secret reference, and the page says so.
  await expect(page.getByRole("alert").filter({ hasText: "secret reference" })).toBeVisible();

  await source(page).fill(
    "---\nformat: 1\nprofile: config@1.0\ntitle: A\n---\n\n## App {data}\n\n| Key | Type | Value |\n|---|---|---|\n| on | text | no |\n",
  );
  await expect(block.locator("option", { hasText: "Table: App" })).toHaveCount(1);
  await expect(page.getByRole("alert").filter({ hasText: "secret reference" })).toHaveCount(0);
  await config();
  await page.getByLabel("Format").selectOption("yaml");
  const [file] = await Promise.all([page.waitForEvent("download"), run.click()]);
  expect(readFileSync(await file.path(), "utf8")).toBe('"on": "no"\n');

  // The changed text is not thrown away without asking.
  page.once("dialog", (dialog) => void dialog.accept());
  await page.getByLabel("Open a file").setInputFiles("../conformance/seal/cases/complete/sealed.tegasx");
  await expect(page.getByText("It is shown read-only")).toBeVisible();
  await expect(source(page)).not.toBeEditable();
});

test("every template opens without errors", async ({ page }) => {
  await page.goto("/editor.html");
  const template = page.getByLabel("Start from a template");
  await expect(template).toBeVisible();
  const values = await template.locator("option").evaluateAll((all) => all.map((o) => (o as HTMLOptionElement).value));
  const names = values.slice(1).map((v) => v.split("/").pop()!.replace(".tegas", ""));
  expect(names.length).toBeGreaterThan(8);
  for (const name of names) {
    await loadTemplate(page, name);
    // The editor is drawn again, with an empty choice, when the template is in.
    await expect(template).toHaveValue("");
    await expect(source(page)).not.toHaveValue("");
    await page.getByRole("tab", { name: "Problems" }).click();
    await expect(page.locator(".problems li.error"), name).toHaveCount(0);
  }
});

test("a first visit shows an example, and it can be saved as PDF and Word", async ({ page }, info) => {
  let asked = 0;
  page.on("dialog", (dialog) => {
    asked++;
    void dialog.accept();
  });
  await page.goto("/editor.html");
  const sample = readFileSync(join(root, "conformance/samples/quotation-booking-en.tegas"), "utf8");
  await expect(source(page)).toHaveValue(sample);
  await expect(page.getByText("This is an example. Change it, or open your own file.")).toBeVisible();
  await expect(page.getByLabel("Start from a template")).toHaveValue("../../conformance/samples/quotation-booking-en.tegas");
  await expect(page.getByRole("status").first()).toContainText("No problems found.");
  await expect(page.getByRole("region", { name: "Preview" }).locator("h1")).toBeVisible();

  await page.getByRole("tab", { name: "Export" }).click();
  await expect(page.getByLabel("Format")).toHaveValue("pdf");
  const run = page.getByRole("button", { name: "Export", exact: true });
  const saved = async () => {
    const [file] = await Promise.all([page.waitForEvent("download"), run.click()]);
    return { name: file.suggestedFilename(), bytes: readFileSync(await file.path()) };
  };
  await fits(page);
  await shot(page, info, "editor-first-visit");
  // By the keyboard, and the button keeps the focus.
  const [made] = await Promise.all([page.waitForEvent("download"), run.press("Enter")]);
  expect(made.suggestedFilename()).toBe("quotation-booking-en.pdf");
  await expect(run).toBeFocused();
  await expect(run).not.toHaveAttribute("aria-disabled");
  // The same bytes as the command.
  const out = info.outputPath("command.pdf");
  const command = await cli(info.outputPath("home"), ["export", "pdf", join(root, "conformance/samples/quotation-booking-en.tegas"), "-o", out]);
  expect(command.code, command.err).toBe(0);
  expect(readFileSync(await made.path()).equals(readFileSync(out))).toBe(true);
  await page.getByLabel("Format").selectOption("docx");
  const word = await saved();
  expect(word.name).toBe("quotation-booking-en.docx");
  expect(word.bytes.subarray(0, 2).toString()).toBe("PK");

  await page.getByLabel("Open a file").setInputFiles({ name: "mine.tegas", mimeType: "text/plain", buffer: Buffer.from("mine") });
  await expect(source(page)).toHaveValue("mine");
  await expect(page.getByText("This is an example.")).toHaveCount(0);
  expect(asked).toBe(0);
});

test("the example of a first visit is in the language of the page", async ({ page }) => {
  await page.addInitScript(() => localStorage.setItem("tegas.lang", "id"));
  await page.goto("/editor.html");
  await expect(page.getByLabel("Teks dokumen")).toHaveValue(/\nlang: id\n/);
  await expect(page.getByText("Ini contoh. Ubah teksnya, atau buka berkas Anda sendiri.")).toBeVisible();
});

test("a PDF engine that does not arrive is said, and can be asked again", async ({ page }) => {
  await page.goto("/editor.html");
  await page.getByRole("tab", { name: "Export" }).click();
  await page.route(/engine_bg[^/]*\.gzip/, (route) => route.abort());
  const run = page.getByRole("button", { name: "Export", exact: true });
  await run.click();
  await expect(page.getByRole("alert").filter({ hasText: "Check the connection" })).toBeVisible();
  await page.unroute(/engine_bg[^/]*\.gzip/);
  const [file] = await Promise.all([page.waitForEvent("download"), run.click()]);
  expect(file.suggestedFilename()).toBe("quotation-booking-en.pdf");
});

/** A front matter and pictures, for the test of folders. */
const pictures = (...paths: string[]) =>
  `---\nformat: 1\nprofile: record@1.0\ntitle: A\ndate: 2026-12-24\nowner: Hana\nstatus: accepted\nlang: en\n---\n\n## Context\n\n${paths.map((path) => `![A](${path})`).join("\n\n")}\n\n## Decision\n\nYes.\n\n## Consequences\n\nB.\n`;
const onePixel = {
  name: "a.png",
  mimeType: "image/png",
  buffer: Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAAAAAA6fptVAAAACklEQVR4nGNoAAAAggCBd81ytgAAAABJRU5ErkJggg==", "base64"),
};

test("an attached file takes the folder that the document names", async ({ page }) => {
  page.on("dialog", (dialog) => void dialog.accept());
  await page.goto("/editor.html");
  await setText(page, pictures("pics/a.png"));
  const status = page.locator(".actions-row [role=status]");
  await expect(status).toContainText("Errors: 1");
  await page.getByLabel("Attach files").setInputFiles(onePixel);
  await expect(page.getByText("Attached: pics/a.png")).toBeVisible();
  await expect(status).toContainText("No problems found.");
  await expect(page.getByRole("region", { name: "Preview" }).locator("img")).toBeVisible();

  // A document that is opened after it names another folder.
  await page.getByLabel("Open a file").setInputFiles({ name: "b.tegas", mimeType: "text/plain", buffer: Buffer.from(pictures("shots/a.png")) });
  await expect(page.getByText("Attached: shots/a.png")).toBeVisible();
  await expect(status).toContainText("No problems found.");

  // Two paths fit, so the name stays as it is.
  await page.reload();
  await setText(page, pictures("x/a.png", "y/a.png"));
  await expect(status).toContainText("Errors: 2");
  await page.getByLabel("Attach files").setInputFiles(onePixel);
  await expect(page.getByText("Attached: a.png")).toBeVisible();
  await page.getByRole("tab", { name: "Problems" }).click();
  await expect(page.locator(".problems li.error").filter({ hasText: "T1704" })).toHaveCount(2);
});

test("the result of a small document comes at once", async ({ page }) => {
  await page.goto("/editor.html");
  await expect(source(page)).toBeVisible();
  await setText(page, "---\nformat: 1\n---\n\n## A\n\n[x]{count}\n");
  await expect(page.locator(".actions-row [role=status]")).toContainText("Errors:", { timeout: 2000 });
});

test("example files do not stay for a document that the user opens", async ({ page }) => {
  await page.goto("/editor.html");
  await loadTemplate(page, "user-guide-invoice-en");
  await expect(page.getByText("Attached: new-invoice.png")).toBeVisible();
  await expect(page.getByText("The attached files are made-up examples.")).toBeVisible();
  const text = await source(page).inputValue();
  await page.getByLabel("Open a file").setInputFiles({ name: "mine.tegas", mimeType: "text/plain", buffer: Buffer.from(text) });
  // The own document names a file that the user did not attach.
  await page.getByRole("tab", { name: "Problems" }).click();
  await expect(page.locator(".problems li.error").filter({ hasText: "T1704" })).toHaveCount(1);
});

test("the focus outline of a problem is not cut off by its list", async ({ page }) => {
  await page.goto("/editor.html");
  await source(page).fill("---\nformat: 1\n---\n\n## A\n\n[x]{count}\n");
  await page.getByRole("tab", { name: "Problems" }).click();
  // The list is drawn again when the check of the new text is done.
  await expect(page.getByRole("status")).toContainText("Errors: 3");
  const jump = page.locator(".problems .jump").first();
  await jump.focus();
  await page.keyboard.press("Shift+Tab");
  await page.keyboard.press("Tab");
  await jump.focus();
  const outline = await jump.evaluate((e) => {
    const style = getComputedStyle(e);
    return { style: style.outlineStyle, width: parseFloat(style.outlineWidth), offset: parseFloat(style.outlineOffset) };
  });
  expect(outline.style).toBe("solid");
  // The list scrolls, so anything outside the button is cut off.
  expect(outline.offset + outline.width).toBeLessThanOrEqual(0);
});

test("the preview keeps its focus outline, and fixes are filled only when there are any", async ({ page }) => {
  await page.goto("/editor.html");
  await loadTemplate(page, "api-orders-en");
  const fix = page.getByRole("button", { name: "Apply safe fixes" });
  await expect(fix).toBeDisabled();
  await expect(fix).not.toHaveClass(/primary/);
  await page.getByRole("tab", { name: "Preview" }).focus();
  await page.keyboard.press("Home");
  await expect(page.getByRole("tab", { name: "Problems" })).toBeFocused();
  await page.keyboard.press("ArrowRight");
  const preview = page.getByRole("region", { name: "Preview" });
  await preview.focus();
  // Beside the text, the panel scrolls and cuts off what is outside the preview.
  if (page.viewportSize()!.width >= 960) await expect(preview).toHaveCSS("outline-offset", "-2px");

  await source(page).fill((await source(page).inputValue()).replace("---\n\n", "---\n\n\n"));
  await expect(fix).toHaveClass(/primary/);
});

test("the large text box shows focus with a 1px border and a soft halo", async ({ page }) => {
  await page.emulateMedia({ colorScheme: "light" });
  await page.goto("/editor.html");
  await source(page).focus();
  const box = page.locator(".code");
  await expect(box).toHaveCSS("border-top-width", "1px");
  // The focus colour on white is far above 3:1; the halo is the signal-100 token.
  await expect(box).toHaveCSS("border-top-color", "rgb(13, 35, 139)");
  await expect(box).toHaveCSS("box-shadow", "rgb(232, 235, 248) 0px 0px 0px 3px");
});

test("the built page is served with the headers that are documented for hosting", async ({ page }) => {
  const readme = readFileSync("README.md", "utf8");
  const block = /Send these headers[\s\S]*?```text\n([\s\S]*?)```/.exec(readme)![1]!;
  for (const path of ["/", "/editor.html"]) {
    const response = await page.goto(path);
    for (const line of block.trim().split("\n")) {
      const [name, value] = line.split(": ");
      expect(response!.headers()[name!.toLowerCase()], line).toBe(value);
    }
    // A build, not the development server.
    expect(await response!.text()).toMatch(/assets\/[^"]+\.js/);
  }
});

// Each browser words its message its own way, and `watch` must know them all.
test("a break of the security policy is noticed", async ({ page }) => {
  await page.setContent(
    `<meta http-equiv="Content-Security-Policy" content="default-src 'none'"><style>p { color: red }</style>`,
  );
  await expect.poll(() => failures.length).toBeGreaterThan(0);
  failures.length = 0;
});

test("a file can be opened with the keyboard only", async ({ page, browserName }) => {
  await page.goto("/");
  const open = page.getByLabel("Open a sealed file (.tegasx)");
  // Safari moves through links only with Option+Tab, so start from the control before.
  const tab = browserName === "webkit" ? "Alt+Tab" : "Tab";
  for (let i = 0; i < 20 && !(await open.evaluate((e) => e === document.activeElement)); i += 1) {
    await page.keyboard.press(tab);
  }
  await expect(open).toBeFocused();
});

const newParts =
  "---\nformat: 1\nprofile: record@1.0\ntitle: A\ndate: 2026-12-24\nowner: Hana\nstatus: accepted\nlang: en\ncontents: 2\n---\n\n## Context\n\n> Only an admin sees this tab.\n\n## Decision\n\nYes.\n\n## Consequences\n\n| Name {text} | Signature {handwritten} |\n|---|---|\n| Budi Sample | |\n";

test("a document with contents, a note and a column to fill with a pen", async ({ page }) => {
  await page.goto("/editor.html");
  await setText(page, newParts);
  await expect(page.getByText("No problems found.").first()).toBeVisible();
  const preview = page.getByRole("region", { name: "Preview" });
  await expect(preview.locator('a[href^="#"]').filter({ hasText: "Decision" })).toBeVisible();
  await expect(preview.locator(".note")).toHaveText("Only an admin sees this tab.");
  await expect(preview.locator("td.pen")).toHaveText("Signature:");

  await page.getByRole("tab", { name: "Export" }).click();
  const saved = async (format: string) => {
    await page.getByLabel("Format").selectOption(format);
    const [file] = await Promise.all([
      page.waitForEvent("download"),
      page.getByRole("button", { name: "Export", exact: true }).click(),
    ]);
    return await file.path();
  };
  expect(readFileSync(await saved("pdf")).subarray(0, 5).toString()).toBe("%PDF-");
  const word = execFileSync("unzip", ["-p", await saved("docx"), "word/document.xml"]).toString();
  expect(word).toContain("TOC ");
  expect(word).toContain("tegas-note");
  expect(word).toContain('w:trHeight w:val="1417"');
});

test("a character that the PDF fonts do not have is named with its line and column", async ({ page }) => {
  await page.goto("/editor.html");
  await setText(page, newParts.replace("Yes.", "The word \u4e2d."));
  await expect(page.getByText("No problems found.").first()).toBeVisible();
  await page.getByRole("tab", { name: "Export" }).click();
  await page.getByRole("button", { name: "Export", exact: true }).click();
  await expect(page.getByText("line 18, column 10: The PDF fonts do not have the character U+4E2D.")).toBeVisible({
    timeout: 120_000,
  });
});

const OWN = join(root, "conformance/profiles/blank@1.0.json");
const OWN_DOC = "---\nformat: 1\nprofile: blank@1.0\ntitle: T\nlang: en\n---\n\n## Items\n\n| Item {text} |\n|-------------|\n| A           |\n";
const ADD = "If blank@1.0 is your own profile, add its file blank@1.0.json with Attach files.";

/** The editor with a document of a profile that the page does not have. */
async function ownDocument(page: Page): Promise<void> {
  await page.goto("/editor.html");
  await expect(page.getByRole("status").first()).toContainText("No problems found.");
  await setText(page, OWN_DOC);
  // Read aloud, and also beside the problem itself.
  await expect(page.getByRole("status").first()).toContainText(ADD);
  await page.getByRole("tab", { name: "Problems" }).click();
  await expect(page.getByRole("button", { name: /T2001/ })).toContainText(ADD);
}

async function saved(page: Page): Promise<{ name: string; bytes: Buffer }> {
  const [file] = await Promise.all([page.waitForEvent("download"), page.getByRole("button", { name: "Export", exact: true }).click()]);
  return { name: file.suggestedFilename(), bytes: readFileSync(await file.path()) };
}

test("an own profile is attached with the button and used by the check and the exports", async ({ page }, info) => {
  await ownDocument(page);
  await page.getByLabel("Attach files").setInputFiles(OWN);
  await expect(page.getByRole("status").first()).toHaveText("No problems found.");
  await expect(page.getByLabel("Attach files")).toBeFocused();
  await expect(page.getByText("Attached: blank@1.0.json")).toBeVisible();
  await page.getByRole("tab", { name: "Preview" }).click();
  await expect(page.getByRole("region", { name: "Preview" }).locator("h1")).toBeVisible();
  await fits(page);

  await page.getByRole("tab", { name: "Export" }).click();
  const doc = info.outputPath("own.tegas");
  writeFileSync(doc, OWN_DOC);
  const out = info.outputPath("command.pdf");
  const command = await cli(info.outputPath("home"), ["export", "pdf", doc, "-o", out, "--profile-dir", join(root, "conformance/profiles")]);
  expect(command.code, command.err).toBe(0);
  expect((await saved(page)).bytes.equals(readFileSync(out))).toBe(true);
  for (const format of ["docx", "md", "latex"]) {
    await page.getByLabel("Format").selectOption(format);
    expect((await saved(page)).bytes.length).toBeGreaterThan(20);
  }
  await page.getByLabel("Block").selectOption("table:0");
  for (const format of ["xlsx", "csv"]) {
    await page.getByLabel("Format").selectOption(format);
    expect((await saved(page)).name).toBe(`table-1.${format}`);
  }
});

test("an own profile can be dropped on the editor", async ({ page }) => {
  await ownDocument(page);
  const data = await page.evaluateHandle((text) => {
    const data = new DataTransfer();
    data.items.add(new File([text], "blank@1.0.json", { type: "application/json" }));
    return data;
  }, readFileSync(OWN, "utf8"));
  await source(page).dispatchEvent("dragover", { dataTransfer: data });
  await source(page).dispatchEvent("drop", { dataTransfer: data });
  await expect(page.getByRole("status").first()).toHaveText("No problems found.");
  await expect(page.getByText("Attached: blank@1.0.json")).toBeVisible();
  await expect(source(page)).toHaveValue(OWN_DOC);
});

test("while attached files are read, the page says so in place of the old problems", async ({ page }) => {
  await ownDocument(page);
  await page.evaluate(() => {
    const read = File.prototype.arrayBuffer;
    const held = new Promise<void>((done) => addEventListener("read-now", () => done(), { once: true }));
    File.prototype.arrayBuffer = async function () {
      await held;
      if (this.name === "broken.png") throw new Error("not readable");
      return read.call(this);
    };
  });
  const status = page.getByRole("status").first();
  await page.getByLabel("Attach files").setInputFiles({ name: "broken.png", mimeType: "image/png", buffer: Buffer.from("x") });
  await expect(status).toHaveText("Working…");
  await page.evaluate(() => dispatchEvent(new Event("read-now")));
  await expect(status).toContainText(ADD);
  await expect(page.getByText("not readable")).toBeVisible();
  await page.getByLabel("Attach files").setInputFiles(OWN);
  await expect(status).toHaveText("No problems found.");
});

test("a broken profile and a changed released one are said in the words of the engine", async ({ page }) => {
  await ownDocument(page);
  const attach = (name: string) => page.getByLabel("Attach files").setInputFiles({ name, mimeType: "application/json", buffer: Buffer.from("{") });
  await attach("blank@1.0.json");
  await expect(page.getByRole("button", { name: /T2002/ })).toContainText("The profile `blank@1.0` is wrong");
  await expect(page.getByText(ADD)).toHaveCount(0);
  await attach("record@1.0.json");
  await setText(page, OWN_DOC.replace("blank@1.0", "record@1.0"));
  await expect(page.getByRole("button", { name: /T2002/ })).toContainText("changed copy of a released profile");
});

test("a character that LaTeX lacks is named with its line and column", async ({ page }) => {
  await page.goto("/editor.html");
  await expect(page.getByRole("status").first()).toContainText("No problems found.");
  await setText(page, "---\nformat: 1\nprofile: record@1.0\ntitle: T\nlang: en\ndate: 2026-12-07\nowner: Ana\nstatus: accepted\n---\n\n## Context\n\nA \u{1f600}\n\n## Decision\n\nB.\n\n## Consequences\n\nC.\n");
  await expect(page.getByRole("status").first()).toContainText("No problems found.");
  await page.getByRole("tab", { name: "Export" }).click();
  // The check of the new text draws the panel again, so wait for it.
  await expect(page.getByRole("option", { name: "Whole document: T", exact: true })).toBeAttached();
  await page.getByLabel("Format").selectOption("latex");
  await page.getByRole("button", { name: "Export", exact: true }).click();
  await expect(page.getByRole("tabpanel").getByRole("alert")).toContainText("line 13, column 3");
});
