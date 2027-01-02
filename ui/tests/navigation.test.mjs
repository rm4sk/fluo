import test from "node:test";
import assert from "node:assert/strict";
import { initial, navigate, step, keyDirection, sessionScope, sessionRequest } from "../src/navigation.ts";

const detail = (id) => ({ page: "detail", id });

test("Only a game detail requests session rows, including after back and forward", () => {
  for (const page of ["library", "scan", "settings"]) {
    assert.equal(sessionRequest(sessionScope({ page })), "none");
  }
  const game = navigate(initial(), detail(17));
  const stats = navigate(game, { page: "stats" });
  assert.equal(sessionRequest(sessionScope(stats.current)), "none");
  const again = step(stats, "back");
  assert.deepEqual(sessionRequest(sessionScope(again.current)), { game: 17 });
  assert.equal(sessionScope(step(again, "forward").current), "none");
  assert.notEqual(sessionScope(detail(17)), sessionScope(detail(18)));
});

test("Back reopens the actual previous game, and a new page clears forward history", () => {
  const a = navigate(initial(), detail(1));
  const b = navigate(a, detail(2));
  assert.equal(navigate(b, detail(2)), b);
  const c = navigate(b, { page: "stats" });
  const d = step(c, "back");
  assert.deepEqual(d.current, detail(2));
  assert.deepEqual(step(d, "forward"), c);
  const e = navigate(d, { page: "settings" });
  assert.equal(step(e, "forward"), e);
  assert.deepEqual(step(step(e, "back"), "back").current, detail(1));
});

test("Keep the last 20 places, skipping missing games in both directions", () => {
  let h = initial();
  for (let id = 1; id <= 24; id++) h = navigate(h, detail(id));
  assert.equal(h.back.length, 20);
  h = step(h, "back", (id) => id !== 23);
  assert.deepEqual(h.current, detail(22));
  assert.deepEqual(step(h, "forward", () => false).forward, []);
  for (let i = 0; i < 25; i++) h = step(h, "back");
  assert.deepEqual(h.current, detail(4));
  assert.equal(step(h, "back"), h);
});

test("Only browser keys and Alt navigation shortcuts are intercepted", () => {
  assert.equal(keyDirection({ key: "ArrowLeft", altKey: true }), "back");
  assert.equal(keyDirection({ key: "BrowserForward" }), "forward");
  assert.equal(keyDirection({ key: "ArrowRight", altKey: true, ctrlKey: true }), null);
  assert.equal(keyDirection({ key: "ArrowRight" }), null);
  assert.equal(keyDirection({ key: "Backspace" }), null);
  assert.equal(keyDirection({ key: "Backspace", altKey: true }), "back");
});
