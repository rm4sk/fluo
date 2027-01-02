import test from "node:test";
import assert from "node:assert/strict";
import { binding, candidateSubtitle, releaseDate, duration, languageList, platformList } from "../src/vndb.ts";
import { mergeDraft } from "../src/catalog.ts";

test("release dates preserve partial precision, leap days and unknown values across locales", () => {
  assert.equal(releaseDate("2024-02-29", "en"), "February 29, 2024");
  assert.equal(releaseDate("2024-02", "en"), "February 2024");
  assert.equal(releaseDate("2023-02-29", "ru"), "2023-02-29");
  assert.equal(releaseDate("2024-13", "ja"), "2024-13");
  assert.equal(releaseDate("2026", "uk"), "2026");
  assert.equal(releaseDate("TBA", "ru"), "Не объявлено");
});
test("VNDB duration uses minutes before category and unknown codes stay readable", () => {
  assert.equal(duration(90, 4, "en"), "≈ 1 hr, 30 min");
  assert.equal(duration(30, null, "en"), "≈ 30 min");
  assert.equal(duration(60, null, "en"), "≈ 1 hr");
  assert.equal(duration(0, 3, "ru"), "Средняя (10–30 ч)");
  assert.equal(duration(null, 9, "en"), "");
  assert.equal(languageList(["ja","pt-br","!?"], "en"),"Japanese, Portuguese (Brazil), !?");
  assert.equal(platformList(["win","web","psv","other"]), "Windows, Браузер, PS Vita, other");
});

test("VNDB binding requests contain identifiers and user choices only", () => {
  const game = { id: 7, vndb_id: "v4", folder: "C:/private", notes: "secret" };
  const candidate = { id: "v42", cached: true, title: "test" };
  assert.deepEqual(binding(game, candidate, "keep"), {
    game: 7,
    expected: "v4",
    id: "v42",
    language: "keep",
    online: false,
  });
  assert.equal(binding({ ...game, vndb_id: null }, { ...candidate, cached: false }, "ru").online, true);
});
test("A user title edit made while waiting survives a VNDB name change", () => {
  const saved = { title: "Game" };
  const updated = { title: "Лето" };
  assert.equal(mergeDraft({ title: "Моя игра" }, saved, updated).title, "Моя игра");
  assert.equal(mergeDraft(saved, saved, updated).title, "Лето");
});
test("Search labels omit absent fields and convert the VNDB score to ten points", () => {
  const row = { id: "v42", released: null, developers: [], rating: null };
  assert.equal(candidateSubtitle(row), "v42");
  assert.equal(
    candidateSubtitle({ ...row, released: "2023-02-01", developers: ["A", "B"], rating: 88.5 }),
    "v42 · 2023 · A, B · 8,85 / 10",
  );
});
