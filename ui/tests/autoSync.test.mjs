import test from "node:test";
import assert from "node:assert/strict";
import { autoFields, autoError, needsApproval } from "../src/autoSync.ts";
const defaults = {
  enabled: true,
  status: true,
  vote: true,
  notes: false,
  startup: true,
  exit: true,
  minutes: 30,
};
test("Approval lists the actual fields and treats VNDB playtime as separate consent", () => {
  assert.equal(autoFields(defaults, true), "статусы, оценки");
  assert.equal(autoFields({ ...defaults, notes: true }, false), "статусы, оценки, заметки VNDB");
  assert.equal(
    autoFields({ ...defaults, notes: true }, true),
    "статусы, оценки, заметки VNDB с игровым временем",
  );
  assert.ok(needsApproval({ ...defaults, enabled: false }, defaults));
  assert.ok(needsApproval(defaults, { ...defaults, notes: true }));
  assert.equal(needsApproval(defaults, { ...defaults, enabled: false }), false);
  assert.equal(needsApproval(defaults, { ...defaults, vote: false }), false);
});
test("A zero interval only disables periodic checks and invalid inputs cannot be saved", () => {
  for (const minutes of [0, 1, 1440]) assert.equal(autoError({ ...defaults, minutes }), "");
  for (const minutes of [-1, 0.5, 1441, undefined, NaN]) assert.ok(autoError({ ...defaults, minutes }));
  assert.ok(autoError({ ...defaults, status: false, vote: false }));
  assert.equal(autoError({ ...defaults, enabled: false, status: false, vote: false }), "");
});
