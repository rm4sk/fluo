import test from "node:test";
import assert from "node:assert/strict";
import {
  caption,
  invalidServer,
  languages,
  canAutoTranslate,
  translationRequest,
  createTranslationTask,
} from "../src/translation.ts";

test("Only a locally enabled translator can start on open", () => {
  assert.equal(canAutoTranslate({ enabled: false, auto: true }), false);
  assert.equal(canAutoTranslate({ enabled: true, auto: false }), false);
  assert.equal(canAutoTranslate({ enabled: true, auto: true }), true);
  assert.equal(Object.keys(languages).length, 15);
  assert.equal(
    caption({ service: "mymemory", target: "zh-CN", cached: true }),
    "MyMemory · 中文 · Из кэша",
  );
});
test("Lingva accepts a HTTPS base path without secrets or a query", () => {
  assert.equal(invalidServer("https://example.org/lingva/"), false);
  for (const raw of [
    "",
    "http://example.org",
    "https://a@b",
    "https://test:secret@host",
    "https://example.org?token=x",
    "https://invalid/#x",
    "https://example.org\\path",
  ])
    assert.equal(invalidServer(raw), true, raw);
});
test("Translation IPC sends only identifiers and explicit intent", () => {
  assert.deepEqual(
    translationRequest({ id: 42, vndb_id: "v7", description: "text", notes: "private" }, "token", true),
    { game: 42, vn: "v7", token: "token", auto: true },
  );
  assert.deepEqual(translationRequest(null, "demo", false), {
    game: null,
    vn: null,
    token: "demo",
    auto: false,
  });
});
test("Cancelling or closing a card discards late results, including errors", async () => {
  const pending = [];
  const cancel = [];
  const api = (method, args) => {
    if (method === "cancel_translation") {
      cancel.push(args.token);
      return Promise.resolve();
    }
    return new Promise((resolve, reject) => pending.push({ resolve, reject, args }));
  };
  const task = createTranslationTask(api);
  const old = task.run(null, false);
  task.cancel();
  const next = task.run(null, false);
  pending[0].reject(new Error("late error"));
  assert.equal(await old, undefined);
  assert.notEqual(pending[0].args.token, pending[1].args.token);
  assert.deepEqual(cancel, [pending[0].args.token]);
  pending[1].resolve({ text: "Первый" });
  assert.deepEqual(await next, { text: "Первый" });
  const last = task.run(null, false);
  task.cancel();
  pending[2].resolve({ text: "Поздний ответ" });
  assert.equal(await last, undefined);
  assert.equal(cancel.length, 2);
});
