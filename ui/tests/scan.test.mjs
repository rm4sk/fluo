import test from "node:test";
import assert from "node:assert/strict";
import { scanRanges, reviewCount, initialChoices, ready, selected, bulk, folderChoice } from "../src/scan.ts";

test("A single folder accepts a reviewed index or explicit confirmation without a detected executable", () => {
  const plan = { candidates: [{ relative: "a.exe" }, { relative: "b.exe" }], suggested: null };
  for (const index of [null, 2, -1, 0.5, "1"]) assert.equal(folderChoice(plan, index, false), false);
  assert.equal(folderChoice(plan, 1, false), true);
  assert.equal(folderChoice(plan, null, true), false);
  const empty = { candidates: [], suggested: null };
  assert.equal(folderChoice(empty, null, false), false);
  assert.equal(folderChoice(empty, null, true), true);
  assert.equal(folderChoice(empty, 0, true), false);
});

const rows = [
  { action: "add", suggested: 0, candidates: [{}] },
  { action: "add", suggested: null, candidates: [{}, {}] },
  { action: "move", suggested: 1, candidates: [{}, {}] },
  { action: "missing", suggested: null, candidates: [] },
  { action: "returned", suggested: null, candidates: [] },
];

test("Only certain new titles are preselected", () => {
  const choices = initialChoices(rows);
  assert.deepEqual(selected(rows, choices), [{ row: 0, exe: 0 }]);
  assert.equal(ready(rows[1], choices[1]), false);
  assert.equal(ready(rows[2], choices[2]), true);
  assert.equal(ready(rows[3], choices[3]), true);
});

test("Bulk selection skips unresolved executable choices and respects a manual path", () => {
  const choices = initialChoices(rows);
  const all = bulk(rows, choices, true);
  assert.deepEqual(selected(rows, all), [
    { row: 0, exe: 0 },
    { row: 2, exe: 1 },
    { row: 3, exe: null },
    { row: 4, exe: null },
  ]);
  all[1] = { checked: true, exe: 1 };
  assert.deepEqual(selected(rows, all)[1], { row: 1, exe: 1 });
  const cleared = bulk(rows, all, false);
  assert.equal(cleared[1].exe, 1);
  assert.deepEqual(selected(rows, cleared), []);
});

test("A checkbox cannot approve an out-of-range executable", () => {
  const choices = initialChoices(rows);
  choices[0].exe = 1;
  assert.deepEqual(selected(rows, choices), []);
});

test("Steam reviews alone surface a result without preselecting any library changes", () => {
  const plan = { rows: [], steam: { review: [{ game: 42, title: "Test" }] } };
  assert.equal(reviewCount(plan), 1);
  assert.deepEqual(selected(plan.rows, initialChoices(plan.rows)), []);
  assert.equal(reviewCount({ ...plan, rows }), 1 + rows.length);
  assert.equal(reviewCount({ ...plan, steam: { review: [] } }), 0);
});

test("Scan ranges cover every proposal once, including a partial final page", () => {
  assert.deepEqual(scanRanges(0), []);
  assert.deepEqual(scanRanges(50), [{ start: 0, end: 50 }]);
  assert.deepEqual(scanRanges(51), [{ start: 0, end: 50 }, { start: 50, end: 51 }]);
  const pages = scanRanges(5000);
  assert.equal(pages.length, 100);
  assert.ok(pages.every(({ start, end }, i) => start === i * 50 && end === start + 50));
});

test("Selections on separate pages are submitted with their original scan indices", () => {
  const games = Array.from({ length: 103 }, () => rows[1]);
  const pages = scanRanges(games.length);
  const picks = initialChoices(games);
  picks[pages[0].start] = { checked: true, exe: 0 };
  picks[pages[1].start] = { checked: true, exe: 1 };
  picks[pages[2].end - 1] = { checked: true, exe: 1 };
  const expected = [{ row: 0, exe: 0 }, { row: 50, exe: 1 }, { row: 102, exe: 1 }];
  assert.deepEqual(selected(games, picks), expected);
  const cleared = bulk(games, picks, false);
  assert.deepEqual(selected(games, cleared), []);
  assert.deepEqual(selected(games, bulk(games, cleared, true)), expected);
});
