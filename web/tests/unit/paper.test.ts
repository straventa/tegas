import assert from "node:assert/strict";
import { test } from "node:test";

import { kindWords, resultWords, verdict } from "../../src/paper-words.ts";

test("a result that is not known means that a person must look", () => {
  assert.equal(resultWords("some-new-result"), "paperUnknown");
  assert.equal(resultWords("toString"), "paperUnknown");
  assert.equal(kindWords("some-new-kind"), "paperUnknown");
  assert.equal(verdict(0, ["compared", "some-new-result"]), "look");
});

test("the words on top follow the exit status", () => {
  assert.equal(verdict(0, ["compared", "compared-coarse"]), "nothing");
  assert.equal(verdict(1, ["compared"]), "differs");
  assert.equal(verdict(3, ["compared"]), "look");
  assert.equal(verdict(2, ["compared"]), "look");
});
