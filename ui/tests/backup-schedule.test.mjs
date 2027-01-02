import test from "node:test";
import assert from "node:assert/strict";
import { languages, message } from "../src/locale.ts";
import { backupProblem, backupDelay, validPlan, BackupChecks } from "../src/backup-schedule.ts";

test("backup errors carry exact space estimates and keep unexpected errors intact", () => {
  const full = "Недостаточно места для резервной копии. Освободите место на диске и повторите попытку.";
  for (const language of Object.keys(languages)) {
    const tr = (key) => message(language, key);
    const notice = backupProblem(full, tr);
    if (language !== "ru") assert.notEqual(notice, full);
    assert.ok(!notice.includes("0"));
    const known = backupProblem("Недостаточно места на диске. Освободите ещё хотя бы 2049 МиБ.", tr);
    assert.ok(known.includes("2049") && !known.includes("{size}"));
    if (language !== "ru") assert.ok(!known.startsWith("Недостаточно"));
    assert.equal(backupProblem("C:\\Тест\\Настройки", tr), "C:\\Тест\\Настройки");
    assert.equal(backupProblem("Настройки", tr), "Настройки");
  }
});

test("the launcher only checks enabled schedules, deferring busy profiles", () => {
  assert.equal(backupDelay({ enabled: false }), 0);
  assert.equal(backupDelay({ enabled: true }), 3600000);
  assert.equal(backupDelay({ enabled: true, deferred: true }), 60000);
  assert.ok(validPlan({ days: 1, keep: 100 }) && validPlan({ days: 365, keep: 1 }));
  for (const [days, keep] of [
    [0, 5],
    [366, 5],
    [1, 0],
    [1, 101],
    [2.5, 4],
    [undefined, 4],
  ])
    assert.ok(!validPlan({ days, keep }));
});
test("restoring or disabling invalidates delayed callbacks and in-flight results", async () => {
  let finish;
  const results = [];
  const clock = {
    setTimeout: () => {
      throw Error("stale timer");
    },
    clearTimeout: () => {},
  };
  const task = new BackupChecks(
    () =>
      new Promise((r) => {
        finish = r;
      }),
    (v) => results.push(v),
    clock,
  );
  const old = task.refresh();
  task.stop();
  finish({ enabled: true });
  await old;
  assert.deepEqual(results, []);
  const fresh = task.refresh();
  finish({ enabled: false });
  await fresh;
  assert.deepEqual(results, [{ enabled: false }]);
});
