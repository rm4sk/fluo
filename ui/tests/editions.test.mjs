import test from "node:test";
import assert from "node:assert/strict";
import { initialLanguage, languages, matchingEditions, editionSummary } from "../src/editions.ts";
const rows = [
  { Id: "r1", Languages: ["ja", "es"], Rtype: "complete", Mtl: false, Official: true, Publishers: [] },
  {
    Id: "r2",
    Languages: ["en", "ru"],
    Rtype: "partial",
    Mtl: true,
    Official: false,
    Patch: true,
    Publishers: ["Team"],
  },
  { Id: "r3", Languages: ["ru"], Rtype: "trial", Mtl: false, Official: true, Publishers: [] },
];
test("Original picker defaults to the current edition language, then Russian", () => {
  assert.equal(initialLanguage(rows, null), "ru");
  assert.equal(initialLanguage(rows, "r1"), "ja");
  assert.equal(initialLanguage(rows.slice(0, 1), null), "");
  assert.deepEqual(languages(rows), ["ru", "en", "es", "ja"]);
});
test("A selected demo remains available while trials are hidden", () => {
  assert.deepEqual(matchingEditions(rows, "ru", false, true, null), [rows[1]]);
  assert.deepEqual(matchingEditions(rows, "ru", false, true, "r3"), rows.slice(1));
  assert.deepEqual(matchingEditions(rows, "", true, false, "r1"), [rows[1]]);
  assert.deepEqual(matchingEditions(rows, "fr", false, false, null), []);
});
test("Edition summaries mark patches, machine translations and official status", () => {
  const text = editionSummary(rows[1]);
  for (const name of ["Team", "EN", "RU", "неофициальное", "патч", "машинный перевод", "частичное"])
    assert.ok(text.includes(name));
});
