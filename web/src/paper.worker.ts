/** Runs the comparison of paper off the page. A panic ends a WebAssembly module
 * and a hostile scan can run very long, so the page ends this worker then and
 * starts a new one. One request at a time. */
import { unpack } from "./unpack.js";
import type * as Core from "./wasm/core/core.js";
import engineWasm from "./wasm/engine/engine_bg.wasm.gzip?url";
import type * as PaperModule from "./wasm/paper/paper.js";
import paperWasm from "./wasm/paper/paper_bg.wasm.gzip?url";

export type Request =
  /** `verify` is the answer of an earlier `open` of the same file. */
  | { type: "open"; file: Uint8Array; trusted: string; keys: string; verify: string | null; tooOld: string }
  | { type: "file"; bytes: Uint8Array }
  | { type: "page"; name: string; index: number; before: number; total: number; asked: number | null; taken: string }
  | { type: "report"; name: string; entries: string[] };

export interface Answers {
  open: { verify: string | null };
  file: { count: number };
  page: { entry: string; picture: Uint8Array | null };
  report: { report: string };
}

/** `fatal` means that the module cannot be used again. */
export type Reply = { answer: Answers[Request["type"]] } | { error: string; fatal: boolean };

let module: typeof PaperModule | undefined;
let paper: PaperModule.Paper | undefined;
let scan: Uint8Array | undefined;

async function load(tooOld: string): Promise<typeof PaperModule> {
  const loaded = await import("./wasm/paper/paper.js");
  await loaded.default({ module_or_path: await unpack(paperWasm, tooOld) });
  return loaded;
}

/** `verify` of a sealed file, which makes its PDF again: it needs the engine. */
async function verified(file: Uint8Array, trusted: string, keys: string, tooOld: string): Promise<string> {
  const engine = (await import("./wasm/engine/engine.js")) as unknown as typeof Core;
  await engine.default({ module_or_path: await unpack(engineWasm, tooOld) });
  return engine.verify(file, trusted, keys, Date.now() / 1000);
}

async function answer(request: Request): Promise<Answers[Request["type"]]> {
  if (request.type === "open") {
    module = await load(request.tooOld);
    const pdf = new TextDecoder().decode(request.file.subarray(0, 5)) === "%PDF-";
    let verify = pdf ? null : request.verify;
    if (!pdf && verify === null) {
      // What is not a sealed file at all is said without the engine.
      module.Paper.count(request.file);
      verify = await verified(request.file, request.trusted, request.keys, request.tooOld);
    }
    paper = new module.Paper(request.file, verify);
    return { verify };
  }
  if (request.type === "file") {
    scan = request.bytes;
    return { count: module!.Paper.count(scan) };
  }
  if (request.type === "page") {
    const { name, index, before, total, asked, taken } = request;
    const done = paper!.page(scan!, name, index, before, total, asked, taken);
    const result = { entry: done.entry, picture: done.picture ?? null };
    done.free();
    return result;
  }
  return { report: paper!.report(request.name, request.entries) };
}

addEventListener("message", (event: MessageEvent<Request>) => {
  answer(event.data).then(
    (result) => postMessage({ answer: result } satisfies Reply),
    (error: unknown) => {
      // The module gives its errors as text. Anything else is a trap, or a
      // file that did not load: the module starts again.
      const text = typeof error === "string" ? error : error instanceof Error ? error.message : String(error);
      postMessage({ error: text, fatal: typeof error !== "string" } satisfies Reply);
    },
  );
});
