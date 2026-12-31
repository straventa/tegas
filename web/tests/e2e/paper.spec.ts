/** The page that checks a paper: the same answer as `tegas compare`, and what it
 * does when a scan cannot be read. */
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, test, type Page, type TestInfo } from "@playwright/test";

import { cli, download, fits, shot, visitor, watch } from "./helpers.ts";
import { APP, startProvider } from "./provider.ts";
import { root } from "./setup.ts";

const folder = join(root, "web/tests/e2e/paper");
const fixture = (name: string) => join(folder, name);
const PDF = fixture("original.pdf");
const ONE = fixture("page-1.png");
const TWO = fixture("page-2.png");
const NOTE = "This compares pictures. It does not say that the paper or the signatures are genuine. A person decides.";

let failures: string[];
test.beforeEach(({ context }) => {
  failures = [];
  watch(context, [], failures);
});
test.afterEach(() => expect(failures).toEqual([]));

const file = (name: string, buffer: Buffer) => ({ name, mimeType: "image/png", buffer });
const copy = (name: string, path: string) => file(name, readFileSync(path));
type Scan = string | ReturnType<typeof file>;

async function choose(page: Page, scans: Scan[], original = PDF): Promise<void> {
  await page.getByLabel("Original: the sealed file (.tegasx) or the PDF").setInputFiles(original);
  const input = page.getByLabel("Scans or photos of the printed pages");
  if (scans.every((s) => typeof s === "string")) await input.setInputFiles(scans as string[]);
  else await input.setInputFiles(scans.map((s) => (typeof s === "string" ? copy(s.split("/").pop()!, s) : s)));
}

async function check(page: Page, scans: Scan[], original = PDF): Promise<void> {
  await page.goto("/paper.html");
  await choose(page, scans, original);
  await page.getByRole("button", { name: "Compare" }).click();
}

const verdict = (page: Page, words: string) => expect(page.getByRole("heading", { name: words })).toBeFocused({ timeout: 120_000 });

/** Page 1 with something done to it, drawn by the browser. */
async function changed(page: Page, name: string, how: "digit" | "pen"): Promise<ReturnType<typeof file>> {
  await page.goto("/paper.html");
  const address = (path: string) => `data:image/png;base64,${readFileSync(path).toString("base64")}`;
  const made = await page.evaluate(
    async ([one, digit, how]) => {
      const picture = async (source: string) => {
        const image = new Image();
        image.src = source;
        await image.decode();
        return image;
      };
      const base = await picture(one!);
      const canvas = document.createElement("canvas");
      canvas.width = base.width;
      canvas.height = base.height;
      const context = canvas.getContext("2d")!;
      context.drawImage(base, 0, 0);
      if (how === "digit") context.drawImage(await picture(digit!), 707, 1165);
      else {
        context.strokeStyle = "black";
        context.lineWidth = 8;
        context.beginPath();
        context.moveTo(1600, 1500);
        context.bezierCurveTo(1750, 1350, 1850, 1650, 2050, 1450);
        context.stroke();
      }
      return canvas.toDataURL("image/png");
    },
    // `data:` pictures are allowed by the policy of the page.
    [address(ONE), address(fixture("digit.png")), how],
  );
  return file(name, Buffer.from(made.split(",")[1]!, "base64"));
}

/** The report of the page against that of the command, without the paths.
 * `home` holds the logins that the command trusts. */
async function sameAsCommand(page: Page, info: TestInfo, scans: Scan[], original = PDF, home = ""): Promise<Record<string, unknown>> {
  const out = info.outputPath("report.json");
  await download(page, "Save the report", out);
  const mine = JSON.parse(readFileSync(out, "utf8"));
  const temp = mkdtempSync(join(tmpdir(), "tegas-paper-"));
  const paths = scans.map((scan) => {
    if (typeof scan === "string") return scan;
    const path = join(temp, scan.name);
    writeFileSync(path, scan.buffer);
    return path;
  });
  const theirs = JSON.parse((await cli(home || temp, ["compare", ...paths, "--with", original, "--json", "-o", join(temp, "out")])).out);
  const bare = (report: { original: string; scanned: { file: string }[] }) => ({
    ...report,
    original: report.original.split("/").pop(),
    scanned: report.scanned.map((s) => ({ ...s, file: s.file.split("/").pop() })),
  });
  expect(bare(mine)).toEqual(bare(theirs));
  return mine;
}

test("clean scans: nothing found, the same report as the command, and files to save", async ({ page }, info) => {
  const sent: string[] = [];
  page.on("request", (request) => {
    if (request.method() !== "GET") sent.push(request.url());
  });
  await check(page, [ONE, TWO]);
  await verdict(page, "Nothing found in what was compared");
  await expect(page.locator(".verdict")).toContainText(NOTE);
  await expect(page.locator(".verdict")).toContainText("Keep and use those pictures, not the scan PDF.");
  await expect(page.locator(".tag")).toHaveText("preview");
  await expect(page.getByText("The outer 5 mm of the sheet was not checked.")).toHaveCount(2);
  // The fixtures carry page codes, so their identity is checked.
  await expect(page.getByText("The identity of this page was not checked")).toHaveCount(0);
  await expect(page.getByRole("status")).toContainText("Done.");
  const report = await sameAsCommand(page, info, [ONE, TWO]);
  expect(report["exit-code"]).toBe(0);
  const picture = info.outputPath("page-1.png");
  await download(page, "Save page-1.png", picture);
  expect(readFileSync(picture).subarray(1, 4).toString()).toBe("PNG");
  await fits(page);
  await shot(page, info, "paper-nothing");
  expect(sent).toEqual([]);
});

test("a changed digit: print differs, and its box can be gone to by keyboard", async ({ page }, info) => {
  const scan = await changed(page, "digit.png", "digit");
  await page.goto("/paper.html");
  await choose(page, [scan, TWO]);
  const compare = page.getByRole("button", { name: "Compare" });
  await compare.focus();
  await page.keyboard.press("Enter");
  await verdict(page, "Print differs");
  const box = page.getByRole("button", { name: /^Print differs: \d+ x \d+ mm, \d+ mm from the left, \d+ mm from the top$/ });
  await box.first().focus();
  await page.keyboard.press("Enter");
  const view = page.getByRole("region", { name: "Marked picture of Page 1 of 2" });
  await expect(view).toBeFocused();
  await expect(box.first()).toHaveAttribute("aria-current", "true");
  await expect(view.locator(".mark")).toBeVisible();
  // The box is inside what is shown.
  const [outer, inner] = [await view.boundingBox(), await view.locator(".mark").boundingBox()];
  expect(inner!.x).toBeGreaterThanOrEqual(outer!.x);
  expect(inner!.x + inner!.width).toBeLessThanOrEqual(outer!.x + outer!.width);
  await page.getByRole("button", { name: "Zoom out" }).first().press("Enter");
  await expect(view.locator("..").locator(".level")).toContainText("200%");
  // The box is still shown.
  await expect(view.locator(".mark")).toBeInViewport();
  const [after, mark] = [await view.boundingBox(), await view.locator(".mark").boundingBox()];
  expect(mark!.y).toBeGreaterThanOrEqual(after!.y);
  expect(mark!.y + mark!.height).toBeLessThanOrEqual(after!.y + after!.height);
  // And all the way out.
  await page.getByRole("button", { name: "Zoom out" }).first().press("Enter");
  await expect(view.locator("..").locator(".level")).toContainText("100%");
  await expect(view.locator(".mark")).toBeInViewport();
  const [whole, small] = [await view.boundingBox(), await view.locator(".mark").boundingBox()];
  expect(small!.y).toBeGreaterThanOrEqual(whole!.y);
  expect(small!.y + small!.height).toBeLessThanOrEqual(whole!.y + whole!.height);
  await fits(page);
  await shot(page, info, "paper-differs");
  expect((await sameAsCommand(page, info, [scan, TWO]))["exit-code"]).toBe(1);
});

test("pen on blank space: a person must look, in Indonesian too", async ({ page }, info) => {
  const scan = await changed(page, "pen.png", "pen");
  await check(page, [scan, TWO]);
  await verdict(page, "A person must look");
  await expect(page.getByRole("button", { name: /^Added ink:/ })).toBeVisible();
  await page.getByLabel("Language").selectOption("id");
  await expect(page.locator("html")).toHaveAttribute("lang", "id");
  await expect(page.getByRole("heading", { name: "Harus diperiksa orang" })).toBeVisible();
  await expect(page.getByRole("button", { name: /^Tinta tambahan:/ })).toBeVisible();
  await expect(page.locator(".verdict")).toContainText("tidak menyatakan bahwa kertas atau tanda tangannya tidak dipalsukan");
  await expect(page.locator("main")).not.toContainText(/\basli\b/i);
  await fits(page);
  await shot(page, info, "paper-look-id");
  await page.getByLabel("Bahasa").selectOption("en");
  await expect(page.locator("main")).not.toContainText(/authentic/i);
});

test("the worker runs under the policy of the page", async ({ page }) => {
  const policy = page.waitForResponse((r) => r.url().includes("paper.worker")).then((r) => r.headerValue("content-security-policy"));
  await check(page, [ONE, TWO]);
  expect(await policy).toContain("default-src 'none'");
  await verdict(page, "Nothing found in what was compared");
});

test("a missing page is listed", async ({ page }) => {
  await check(page, [ONE]);
  await verdict(page, "A person must look");
  await expect(page.locator(".verdict")).toContainText("Missing pages: 2");
  await expect(page.getByText("Missing: no scanned page is this page.")).toBeVisible();
});

test("a page of another document is not compared", async ({ page }, info) => {
  const scans = [ONE, TWO, fixture("other-1.png")];
  await check(page, scans);
  await verdict(page, "Print differs");
  await expect(page.getByText("A page of another document or version. Not compared.")).toBeVisible();
  await sameAsCommand(page, info, scans);
});

test("a broken scan is said, and the other pages are compared", async ({ page }) => {
  await check(page, [ONE, file("broken.png", Buffer.from("this is no picture")), TWO]);
  await verdict(page, "A person must look");
  await expect(page.locator(".paper-page").filter({ hasText: "broken.png" })).toContainText("This scan could not be read.");
  await expect(page.locator(".paper-page img")).toHaveCount(2);
});

/** A PDF of nothing but `body`, enough for what is checked before it is read. */
const pdf = (name: string, body: string) => ({
  name,
  mimeType: "application/pdf",
  buffer: Buffer.from(`%PDF-1.7\n${body}\n%%EOF\n`),
});

/** An A4 page that draws `picture` and `more`, as a scanner or an editor would
 * write it. */
async function scanPdf(page: Page, name: string, more: string) {
  await page.goto("/paper.html");
  const jpeg = await page.evaluate(async (source) => {
    const image = new Image();
    image.src = source;
    await image.decode();
    const canvas = document.createElement("canvas");
    canvas.width = image.width;
    canvas.height = image.height;
    canvas.getContext("2d")!.drawImage(image, 0, 0);
    return { data: canvas.toDataURL("image/jpeg", 0.9).split(",")[1]!, width: image.width, height: image.height };
  }, `data:image/png;base64,${readFileSync(ONE).toString("base64")}`);
  const bytes = Buffer.from(jpeg.data, "base64");
  const content = `q 595.28 0 0 841.89 0 0 cm /P Do Q ${more}`;
  const buffer = Buffer.concat([
    Buffer.from(
      "%PDF-1.7\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n" +
        "3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 595.28 841.89]/Contents 4 0 R/Resources<</XObject<</P 5 0 R>>>>>>endobj\n" +
        `4 0 obj<</Length ${content.length}>>stream\n${content}\nendstream endobj\n` +
        `5 0 obj<</Type/XObject/Subtype/Image/Width ${jpeg.width}/Height ${jpeg.height}/ColorSpace/DeviceRGB/BitsPerComponent 8/Filter/DCTDecode/Length ${bytes.length}>>stream\n`,
    ),
    bytes,
    Buffer.from("\nendstream endobj\ntrailer<</Root 1 0 R>>\n%%EOF\n"),
  ]);
  return { name, mimeType: "application/pdf", buffer };
}

test("a PDF page with more than pictures is not compared", async ({ page }, info) => {
  const scans = [await scanPdf(page, "typed.pdf", "BT /F 12 Tf 100 500 Td (90.000.000) Tj ET"), TWO];
  await check(page, scans);
  await verdict(page, "A person must look");
  await expect(page.locator(".paper-page").filter({ hasText: "typed.pdf" })).toContainText("holds more than pictures");
  await sameAsCommand(page, info, scans);
});

/** Page 1 with another code beside its own, without its code, or with
 * print moved to the side. */
async function spoiled(page: Page, name: string, how: "code" | "moved" | "bare"): Promise<ReturnType<typeof file>> {
  await page.goto("/paper.html");
  const made = await page.evaluate(
    async ([source, other, how]) => {
      const picture = async (address: string) => {
        const image = new Image();
        image.src = address;
        await image.decode();
        return image;
      };
      const image = await picture(source!);
      const canvas = document.createElement("canvas");
      canvas.width = image.width;
      canvas.height = image.height;
      const context = canvas.getContext("2d")!;
      context.drawImage(image, 0, 0);
      const mm = image.width / 210;
      if (how === "moved") {
        // The lower part stands 14 mm to the side: sharp print that is not where
        // the original has it.
        const [from, to, side] = [100 * mm, image.height - 40 * mm, 14 * mm].map(Math.round) as [number, number, number];
        context.fillStyle = "white";
        context.fillRect(0, from, image.width, to - from);
        context.drawImage(image, 0, from, image.width - side, to - from, side, from, image.width - side, to - from);
      } else if (how === "bare") {
        context.fillStyle = "white";
        context.fillRect(2000, 3150, 250, 250);
      } else {
        // The QR code of another document, with its white margin.
        context.drawImage(await picture(other!), 2000, 3150, 250, 250, 1050, 3100, 250, 250);
      }
      return canvas.toDataURL("image/png");
    },
    [...[ONE, fixture("other-1.png")].map((path) => `data:image/png;base64,${readFileSync(path).toString("base64")}`), how],
  );
  return file(name, Buffer.from(made.split(",")[1]!, "base64"));
}

test("print that does not match the original is said as a difference", async ({ page }, info) => {
  const scans = [await spoiled(page, "moved.png", "moved"), TWO];
  await check(page, scans);
  await verdict(page, "Print differs");
  await expect(page.getByText("The print does not match the original. Check the whole page.")).toBeVisible();
  expect((await sameAsCommand(page, info, scans))["exit-code"]).toBe(1);
});

test("a page with two codes that differ is not compared", async ({ page }, info) => {
  const scans = [await spoiled(page, "two-codes.png", "code"), TWO];
  await check(page, scans);
  await verdict(page, "A person must look");
  await expect(page.locator(".paper-page").filter({ hasText: "two-codes.png" })).toContainText("a page code that is not valid");
  await sameAsCommand(page, info, scans);
});

test("a page without a code, compared by its number, says its identity was not checked", async ({ page }) => {
  const scans = [await spoiled(page, "bare.png", "bare"), TWO];
  await page.goto("/paper.html");
  await choose(page, scans);
  await page.getByLabel("Page number of the first scanned page (optional)").fill("1");
  await page.getByRole("button", { name: "Compare" }).click();
  await expect(page.locator("#result")).toBeFocused({ timeout: 120_000 });
  const bare = page.locator(".paper-page").filter({ hasText: "bare.png" });
  await expect(bare).toContainText("The identity of this page was not checked");
  await expect(bare).toContainText("The outer 5 mm of the sheet was not checked.");
});

test("an encrypted or unread PDF says what to do", async ({ page }) => {
  await check(page, [pdf("locked.pdf", "trailer<</Encrypt 1 0 R>>"), pdf("fax.pdf", "1 0 obj<</Length 1/Filter/JBIG2Decode>>stream\nx\nendstream endobj"), TWO]);
  await verdict(page, "A person must look");
  await expect(page.locator(".paper-page").filter({ hasText: "locked.pdf" })).toContainText("encrypted PDF. Save the scan as PNG or JPEG");
  await expect(page.locator(".paper-page").filter({ hasText: "fax.pdf" })).toContainText("such as JBIG2 or LZW. Save the scan as PNG or JPEG");
  await page.getByLabel("Original: the sealed file (.tegasx) or the PDF").setInputFiles(pdf("locked.pdf", "trailer<</Encrypt 1 0 R>>"));
  await page.getByRole("button", { name: "Compare" }).click();
  await expect(page.getByRole("alert")).toContainText("The original PDF is encrypted.");
});

test("the footer is Indonesian in Indonesian", async ({ page }) => {
  await page.goto("/paper.html");
  await page.getByLabel("Language").selectOption("id");
  const footer = page.getByRole("contentinfo");
  await expect(footer.getByRole("link", { name: "Pemberitahuan pihak ketiga" })).toBeVisible();
  await expect(footer.getByRole("link", { name: "Proyek sumber terbuka oleh Straventa" })).toBeVisible();
});

test("a broken original: nothing is compared", async ({ page }) => {
  await page.goto("/paper.html");
  await page.getByRole("button", { name: "Compare" }).click();
  await expect(page.getByRole("alert")).toContainText("Choose the original and at least one scan first.");
  await page.getByLabel("Original: the sealed file (.tegasx) or the PDF").setInputFiles(file("broken.tegasx", Buffer.from("no")));
  await page.getByLabel("Scans or photos of the printed pages").setInputFiles(ONE);
  await page.getByRole("button", { name: "Compare" }).click();
  await expect(page.getByRole("alert")).toContainText("This is not a PDF or a sealed file that opens.");
  await expect(page.getByRole("heading", { level: 2 })).toHaveCount(0);
});

/** The worker never answers for a file named `hang…`, and dies on `dies…`. */
async function hostile(page: Page): Promise<void> {
  await page.addInitScript(() => {
    const Real = window.Worker;
    window.Worker = class extends Real {
      override postMessage(message: { type?: string; name?: string }, ...rest: never[]): void {
        if (message.type === "page" && message.name!.startsWith("hang")) {
          document.documentElement.dataset.hung = "yes";
          return;
        }
        if (message.type === "page" && message.name!.startsWith("dies")) {
          setTimeout(() => this.dispatchEvent(new Event("error")));
          return;
        }
        super.postMessage(message, ...rest);
      }
    };
  });
}

test("a worker that dies: the page says so and starts a new one", async ({ page }) => {
  await hostile(page);
  await check(page, [copy("dies.png", ONE), TWO]);
  await verdict(page, "A person must look");
  await expect(page.locator(".paper-page").filter({ hasText: "dies.png" })).toContainText("This scan could not be read.");
  await expect(page.locator(".paper-page").filter({ hasText: "page-2.png" })).toContainText("Compared");
});

test("a page that takes too long is ended after a minute", async ({ page }) => {
  await hostile(page);
  await page.clock.install();
  await check(page, [copy("hang.png", ONE), TWO]);
  await expect(page.locator("html")).toHaveAttribute("data-hung", "yes");
  await expect(page.getByRole("status")).toContainText("Comparing scanned page 1 of 2");
  await page.clock.fastForward(61_000);
  await verdict(page, "A person must look");
  await expect(page.locator(".paper-page").filter({ hasText: "hang.png" })).toContainText("it took too long");
  await expect(page.locator(".paper-page img")).toHaveCount(1);
});

test("Stop ends a run, and the next one works", async ({ page }) => {
  await hostile(page);
  await check(page, [copy("hang.png", ONE)]);
  await expect(page.locator("html")).toHaveAttribute("data-hung", "yes");
  await page.getByRole("button", { name: "Stop" }).press("Enter");
  await expect(page.getByText("Stopped. There is no result.")).toBeVisible();
  await expect(page.getByRole("button", { name: "Compare" })).toBeFocused();
  await expect(page.getByRole("heading", { level: 2 })).toHaveCount(0);
  await page.getByLabel("Scans or photos of the printed pages").setInputFiles([ONE, TWO]);
  await page.getByRole("button", { name: "Compare" }).click();
  await verdict(page, "Nothing found in what was compared");
});

test("a sealed file is checked first, and answered as by the command", async ({ browser }, info) => {
  const temp = mkdtempSync(join(tmpdir(), "tegas-paper-"));
  const provider = await startProvider(temp);
  try {
    const home = join(temp, "home");
    for (const domain of ["vendor.example", "client.example"]) {
      await cli(home, ["trust", "register", "--issuer", provider.issuer, "--client-id", APP, "--domain", domain]);
    }
    const sealed = join(temp, "sealed.tegasx");
    const made = await cli(
      home,
      ["seal", fixture("doc.tegas"), "--author", "Hana <hana@vendor.example>", "--signer", "Budi <budi@client.example>",
        "-o", sealed, "--ca-file", provider.ca, "--no-browser"],
      "hana@vendor.example",
    );
    expect(made.code, made.err).toBe(0);
    await cli(home, ["keys", "fetch", "--ca-file", provider.ca]);

    const { context, page } = await visitor(browser, info, provider, failures);
    await check(page, [ONE, TWO], sealed);
    await verdict(page, "Nothing found in what was compared");
    await expect(page.getByText("Its PDF was made again from its source")).toBeVisible();
    await expect(page.getByText("0 of 1 signers signed, 1 of 1 logins confirmed")).toBeVisible();
    await sameAsCommand(page, info, [ONE, TWO], sealed, home);
    await context.close();
  } finally {
    await provider.stop();
    rmSync(temp, { recursive: true, force: true });
  }
});

test("the start of the signing page links to it, and it is linked in the header", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("link", { name: "Check a paper that came back" }).click();
  await expect(page.getByRole("heading", { level: 1 })).toContainText("Check a paper that came back");
  await expect(page.locator("header nav a[aria-current]")).toHaveText("Paper");
  await fits(page);
});
