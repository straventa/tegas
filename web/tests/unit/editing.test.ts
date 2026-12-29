import assert from "node:assert/strict";
import { test } from "node:test";

import { checkDelay, placed } from "../../src/editing.ts";

const file = (n: number) => new Uint8Array([n]);
const names = (files: [string, number][], named: string[]) =>
  [...placed(new Map(files.map(([name, n]) => [name, file(n)])), named)].map(([name, bytes]) => `${name}=${bytes[0]}`);

test("a file takes the folder that the document names", () => {
  assert.deepEqual(names([["a.png", 1]], ["pics/a.png"]), ["pics/a.png=1"]);
  // Named as it is, not named, or two that fit: the name stays.
  assert.deepEqual(names([["a.png", 1]], ["a.png", "pics/a.png"]), ["a.png=1"]);
  assert.deepEqual(names([["b.png", 1]], ["pics/a.png"]), ["b.png=1"]);
  assert.deepEqual(names([["a.png", 1]], ["x/a.png", "y/a.png"]), ["a.png=1"]);
  // Attached again, the newer file wins.
  assert.deepEqual(names([["pics/a.png", 1], ["a.png", 2]], ["pics/a.png"]), ["pics/a.png=2"]);
  // Another document names it elsewhere.
  assert.deepEqual(names([["pics/a.png", 1]], ["a.png"]), ["a.png=1"]);
});

test("after a slow check the editor waits longer", () => {
  assert.equal(checkDelay(0), 250);
  assert.equal(checkDelay(125), 250);
  assert.equal(checkDelay(900), 1800);
});
