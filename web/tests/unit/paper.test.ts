import assert from "node:assert/strict";
import { test } from "node:test";

import { kindWords, resultWords, unreadWords, verdict } from "../../src/paper-words.ts";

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

test("the new results have their words, and none of them counts as compared", () => {
  assert.equal(resultWords("not-pictures"), "paperNotPictures");
  assert.equal(resultWords("bad-code"), "paperBadCode");
  assert.equal(resultWords("does-not-match"), "paperDoesNotMatch");
  for (const result of ["not-pictures", "bad-code", "does-not-match"]) {
    assert.equal(verdict(0, ["compared", result]), "look");
  }
  assert.equal(verdict(1, ["does-not-match"]), "differs");
});

test("a scan that cannot be read says what to do", () => {
  assert.equal(unreadWords('{"code":"encrypted","message":""}'), "paperEncrypted");
  assert.equal(unreadWords('{"code":"filter","message":""}'), "paperFilter");
  assert.equal(unreadWords('{"code":null,"message":""}'), null);
  assert.equal(unreadWords("it took too long"), null);
});
