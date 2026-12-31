/** What the results of a comparison are called on the page. A new result of
 * `tegas compare` gets one line here. One that is not here means that a person
 * must look. */
import type { Key } from "./i18n.ts";

/** `compared`: the page was compared, so it alone asks for nothing. */
const RESULTS: Record<string, { key: Key; compared?: boolean }> = {
  compared: { key: "paperCompared", compared: true },
  "compared-coarse": { key: "paperCoarse", compared: true },
  "too-coarse": { key: "paperTooCoarse" },
  "another-document": { key: "paperForeign" },
  "no-page-code": { key: "paperNoPage" },
  "not-matched": { key: "paperNotMatched" },
  "not-pictures": { key: "paperNotPictures" },
  "bad-code": { key: "paperBadCode" },
  "does-not-match": { key: "paperDoesNotMatch" },
  "not-read": { key: "paperNotRead" },
};

export function resultWords(result: string): Key {
  return Object.hasOwn(RESULTS, result) ? RESULTS[result]!.key : "paperUnknown";
}

const KINDS: Record<string, Key> = {
  different: "paperDifferent",
  added: "paperAdded",
  covered: "paperCovered",
  unclear: "paperUnclear",
};

export function kindWords(kind: string): Key {
  return Object.hasOwn(KINDS, kind) ? KINDS[kind]! : "paperUnknown";
}

/** Why a scan could not be read, where the module names it and there is
 * something to do. */
const UNREAD: Record<string, Key> = { encrypted: "paperEncrypted", filter: "paperFilter" };

export function unreadWords(error: string): Key | null {
  let code = "";
  try {
    code = String((JSON.parse(error) as { code?: unknown }).code);
  } catch {
    // Not JSON.
  }
  return Object.hasOwn(UNREAD, code) ? UNREAD[code]! : null;
}

export type Verdict = "differs" | "look" | "nothing";

/** The words on top, from the exit status of the report. */
export function verdict(exit: number, results: string[]): Verdict {
  if (exit === 1) return "differs";
  const compared = results.every((r) => Object.hasOwn(RESULTS, r) && RESULTS[r]!.compared === true);
  return exit === 0 && compared ? "nothing" : "look";
}
