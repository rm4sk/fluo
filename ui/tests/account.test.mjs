import test from "node:test";
import assert from "node:assert/strict";
import { canReview, accountLabel, showValue, validToken, filterRows } from "../src/account.ts";
const active = { username: "demo", id: "u1", stored: true, invalid: false, read: true, write: true };
test("Restored metadata cannot unlock a private list, revoked tokens require a new check", () => {
  assert.ok(canReview(active));
  const restored = { ...active, stored: false };
  assert.equal(canReview(restored), false);
  assert.match(accountLabel(restored), /Отключён/);
  for (const denied of [{ invalid: true }, { read: false }, { write: false }, { id: null }])
    assert.equal(canReview({ ...active, ...denied }), false);
});
test("Token entry rejects whitespace and truncation", () => {
  for (const value of ["", "short", "two words 234", "header\nvalue", "x".repeat(2049)])
    assert.equal(validToken(value), false);
  assert.equal(validToken("  test-token-here  "), true);
});
test("VNDB values preserve multiple labels, scale ratings and retain multiline notes", () => {
  assert.equal(showValue("status", "1,3"), "Прохожу + Приостановлено");
  assert.equal(showValue("vote", "87"), "8,7");
  assert.equal(showValue("notes", "A\nB"), "A\nB");
  assert.equal(showValue("vote", ""), "Без оценки");
  const rows = [
    { title: "Лето", vn: "v41", field: "vote" },
    { title: "Зима", vn: "v4", field: "status" },
  ];
  assert.deepEqual(filterRows(rows, "зИма", "all"), [rows[1]]);
  assert.deepEqual(filterRows(rows, "v4", "vote"), [rows[0]]);
});
import {
  reviewChoices,
  decisionId,
  countChoices,
  pendingRows,
  deliveryText,
} from "../src/account.ts";
import { mergeDraft } from "../src/catalog.ts";
test("Decisions stay attached to the same field across filters and default to review", () => {
  const items = [
    { game: 2, field: "vote" },
    { game: 1, field: "notes" },
    { game: 1, field: "status" },
  ];
  const choices = reviewChoices(items, {
    [decisionId(items[1])]: "server",
    [decisionId(items[0])]: "local",
  });
  assert.deepEqual(choices, ["local", "server", "later"]);
  assert.deepEqual(countChoices(choices), { local: 1, server: 1, later: 1 });
});
test("Unknown, held and conflicted fields stay out of the send confirmation", () => {
  const eligible = { pending: true, known: true, conflict: null };
  const rows = [
    eligible,
    { ...eligible, known: false },
    { ...eligible, conflict: "incoming" },
    { ...eligible, pending: false },
  ];
  assert.deepEqual(pendingRows(rows), [eligible]);
  assert.match(
    deliveryText({ sent: 1, failed: 1, matched: 0, skipped: 0, conflicts: 1, cancelled: false }),
    /Конфликтов — 1/,
  );
});
test("An import updates clean fields in a draft and keeps a user edit", () => {
  const before = { rating: 6, status: 1 };
  assert.deepEqual(
    mergeDraft({ rating: 6, status: 2, notes: "draft" }, before, { rating: 7, status: 3 }),
    { rating: 7, status: 2, notes: "draft" },
  );
});
