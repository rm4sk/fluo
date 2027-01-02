import test from "node:test";
import assert from "node:assert/strict";
import { invalid, summary, queueLabel, hasSchedule } from "../src/maintenance.ts";
import { mergeDraft } from "../src/catalog.ts";
const base = { identify: false, refresh: false, link: true, days: 30, threshold: 92, language: "ru" };
test("Manual update and editing preferences never imply startup consent", () => {
  assert.equal(hasSchedule(base), false);
  assert.equal(hasSchedule({ ...base, identify: true }), true);
  assert.equal(hasSchedule({ ...base, refresh: true }), true);
  for (const days of [0, undefined, 366, 1.2]) assert.ok(invalid({ ...base, days }));
  for (const threshold of [59, undefined, 101, 70.5]) assert.ok(invalid({ ...base, threshold }));
  assert.equal(invalid({ ...base, days: 365, threshold: 60 }), "");
});
test("Batch progress distinguishes errors, cancellation and pending review", () => {
  const result = {
    total: 10,
    done: 7,
    updated: 3,
    linked: 1,
    pending: 1,
    missed: 1,
    skipped: 1,
    failed: 0,
    deferred: 3,
    cancelled: false,
    reason: "",
  };
  assert.equal(queueLabel(result, true), "VNDB · 7 из 10");
  assert.match(queueLabel(result, false), /Отложено.*3/);
  assert.match(summary(result), /Выбрать вручную — 1/);
  assert.match(summary(result), /Не найдено — 1/);
  assert.equal(queueLabel({ ...result, cancelled: true, deferred: 0 }, false), "VNDB · Остановлено");
  assert.equal(queueLabel({ ...result, total: 0, done: 0, deferred: 0 }, false), "");
});
test("A title change during background work preserves a user rename", () => {
  assert.equal(mergeDraft({ title: "A" }, { title: "A" }, { title: "B" }).title, "B");
  assert.equal(mergeDraft({ title: "C" }, { title: "A" }, { title: "B" }).title, "C");
  assert.equal(mergeDraft({ title: "C" }, {}, { title: "D" }).title, "C");
});
test("Image consent does not schedule queries or inflate the processed game total", () => {
  assert.equal(hasSchedule({ ...base, images: true, banner: true }), false);
  const p = { total: 1, done: 1, updated: 1, artSaved: 1, artFailed: 1, failed: 0 };
  assert.match(summary(p), /Изображений загружено — 1/);
  assert.match(summary(p), /Ошибок загрузки изображений — 1/);
  assert.match(queueLabel(p, false), /изображения/);
});
