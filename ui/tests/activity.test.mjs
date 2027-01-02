import test from "node:test";
import assert from "node:assert/strict";
import { monthSeries } from "../src/activity.ts";

test("Chart labels stay on the report's local months across New Year", () => {
  const values = { first_month: [2025, 11], months: [0, 3600, 1200] };
  assert.deepEqual(monthSeries(values, "en-US"), [["Nov 25", 0], ["Dec 25", 3600], ["Jan 26", 1200]]);
  assert.ok(monthSeries(values, "ru-RU").every(([label]) => !label.includes(" г.")));
});

test("The chart uses the full month range from the report", () => {
  const rows = monthSeries({ first_month: [2022, 1], months: Array(60).fill(0) }, "en-US");
  assert.equal(rows.length, 60);
  assert.deepEqual(rows.at(-1), ["Dec 26", 0]);
});
