/** One comparison: the pages one by one, each with a deadline, in a worker that
 * is replaced when it dies. */
import type { Answers, Reply, Request } from "./paper.worker.ts";
import workerAddress from "./paper.worker.ts?worker&url";

/** The longest one page may take. A hostile scan can run for very long. */
export const PAGE_MS = 60_000;
/** The original, with the engine that a phone first has to download. */
const OPEN_MS = 300_000;

export class Stopped extends Error {}

/** `fatal`: the worker is gone, with what it held. */
export class Failed extends Error {
  fatal: boolean;
  constructor(message: string, fatal: boolean) {
    super(message);
    this.fatal = fatal;
  }
}

export interface Picture {
  name: string;
  bytes: Uint8Array;
}

export interface Page {
  /** The entry of this page in the report, as JSON. */
  entry: string;
  picture: Picture | null;
  /** Why the page could not be read, in English. */
  error: string | null;
}

export interface Result {
  report: string;
  pages: Page[];
  /** What `verify` said, for a sealed file. */
  verify: string | null;
}

export interface Input {
  original: { name: string; bytes: Uint8Array };
  scans: File[];
  asked: number | null;
  trusted: string;
  keys: string;
  tooOld: string;
}

export type Progress = { step: "open"; engine: boolean } | { step: "page"; page: number; total: number };

export function compare(input: Input, progress: (p: Progress) => void): { done: Promise<Result>; stop: () => void } {
  let worker: Worker | undefined;
  let cancel: ((error: Error) => void) | undefined;
  let stopped = false;
  let verify: string | null = null;

  const end = () => {
    worker?.terminate();
    worker = undefined;
  };

  function send<T extends Request["type"]>(request: Request & { type: T }, ms: number): Promise<Answers[T]> {
    if (stopped) return Promise.reject(new Stopped());
    return new Promise((resolve, reject) => {
      const current = (worker ??= new Worker(workerAddress, { type: "module" }));
      const settle = () => {
        clearTimeout(timer);
        cancel = undefined;
        current.onmessage = current.onerror = null;
      };
      const fail = (error: Error) => {
        settle();
        if (!(error instanceof Failed) || error.fatal) end();
        reject(error);
      };
      const timer = setTimeout(() => fail(new Failed("it took too long", true)), ms);
      cancel = fail;
      current.onmessage = (event: MessageEvent<Reply>) => {
        const reply = event.data;
        if ("error" in reply) return fail(new Failed(reply.error, reply.fatal));
        settle();
        resolve(reply.answer as Answers[T]);
      };
      current.onerror = () => fail(new Failed("the comparison stopped by itself", true));
      current.postMessage(request);
    });
  }

  const open = async () => {
    const { original, trusted, keys, tooOld } = input;
    const request = { type: "open" as const, file: original.bytes, trusted, keys, verify, tooOld };
    verify = (await send(request, OPEN_MS)).verify;
  };
  /** A new worker knows nothing: it gets the original again. */
  const ready = async () => {
    if (!worker) await open();
  };

  const run = async (): Promise<Result> => {
    const sealed = !new TextDecoder().decode(input.original.bytes.subarray(0, 5)).startsWith("%PDF-");
    progress({ step: "open", engine: sealed });
    await open();

    // The pages of all files are counted first: a document without page codes
    // goes by their order.
    const files: { file: File; bytes: Uint8Array; count: number; error: string | null }[] = [];
    for (const file of input.scans) {
      const bytes = new Uint8Array(await file.arrayBuffer());
      try {
        await ready();
        const { count } = await send({ type: "file", bytes }, PAGE_MS);
        files.push({ file, bytes, count, error: null });
      } catch (error) {
        if (!(error instanceof Failed)) throw error;
        files.push({ file, bytes, count: 1, error: error.message });
      }
    }
    const total = files.reduce((sum, f) => sum + f.count, 0);

    const pages: Page[] = [];
    const taken: string[] = [];
    let before = 0;
    for (const { file, bytes, count, error: countError } of files) {
      let loaded: Worker | undefined;
      for (let index = 0; index < count; index += 1) {
        progress({ step: "page", page: before + index + 1, total });
        let error = countError;
        if (error === null) {
          try {
            await ready();
            if (loaded !== worker) {
              await send({ type: "file", bytes }, PAGE_MS);
              loaded = worker;
            }
            const done = await send(
              { type: "page", name: file.name, index, before, total, asked: input.asked, taken: taken.join("\n") },
              PAGE_MS,
            );
            const name = (JSON.parse(done.entry) as { picture: string | null }).picture;
            if (name) taken.push(name);
            pages.push({ entry: done.entry, picture: name && done.picture ? { name, bytes: done.picture } : null, error: null });
            continue;
          } catch (caught) {
            if (!(caught instanceof Failed)) throw caught;
            error = caught.message;
          }
        }
        // The same as `Paper::unread`, without a module that may be gone.
        const entry = {
          file: file.name, "page-in-file": index + 1, page: null, result: "not-read", dpi: null, "boxes-mm": [], picture: null,
        };
        pages.push({ entry: JSON.stringify(entry), picture: null, error });
      }
      before += count;
    }
    await ready();
    const { report } = await send({ type: "report", name: input.original.name, entries: pages.map((p) => p.entry) }, PAGE_MS);
    return { report, pages, verify };
  };

  return {
    done: run().finally(end),
    stop: () => {
      stopped = true;
      const pending = cancel;
      end();
      pending?.(new Stopped());
    },
  };
}
