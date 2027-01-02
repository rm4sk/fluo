import test from "node:test";
import assert from "node:assert/strict";
import { gameReading } from "../src/playback.ts";
import { initialReading, problem, readingStatus } from "../src/reading.ts";

const p = {
  mode: true,
  classic: false,
  clipboard: true,
  server: true,
  client: true,
  port: 6969,
  url: "ws://127.0.0.1:6677",
  ignore: true,
  afk: 60,
};

test("Imported reading sources require a new explicit selection", () => {
  const draft = initialReading(p, false);
  assert.deepEqual([draft.clipboard, draft.server, draft.client], [false, false, false]);
  assert.ok(problem(draft));
  assert.deepEqual(initialReading(p, true), p);
  assert.equal(problem({ ...draft, server: true }), "");
});

test("Reading limits and client address are checked before requesting activation", () => {
  for (const patch of [
    { afk: 8 },
    { afk: 700 },
    { afk: undefined },
    { port: 0 },
    { port: 65536 },
    { url: "ws://localhost:6969" },
    { url: "http://localhost:1234" },
    { url: "ws://site.invalid:1111" },
    { url: "ws://id@localhost:7777" },
  ]) {
    assert.ok(problem({ ...p, ...patch }));
  }
  assert.equal(problem({ ...p, url: "ws://[::1]:6677/hook" }), "");
  assert.equal(problem({ ...p, client: false, url: "" }), "");
});

test("Reading status identifies pending clients and unavailable ports", () => {
  assert.match(readingStatus(p, { failed: true, connected: false, clients: 0 }), /порт/i);
  assert.match(readingStatus(p, { failed: false, connected: false, clients: 2 }), /2/);
  assert.match(readingStatus(p, { failed: false, connected: true, clients: 0 }), /подключён/);
  assert.equal(readingStatus(p, null), "");
});

test("Per-game speed uses all completed time and never duplicates a live or recovered row", () => {
  const rows = [
    { state: 2, game_id: 1, lines_read: 3 },
    { state: 1, game_id: 1, lines_read: 1 },
    { state: 0, game_id: 1, lines_read: 5 },
    { state: 1, game_id: 2, lines_read: 9 },
  ];
  const game = { id: 1, total_seconds: 0, chars_read: 77 };
  assert.deepEqual(gameReading(game, rows), { chars: 77, lines: 4, speed: null });
  assert.equal(gameReading({ ...game, total_seconds: 29 }, rows).speed, null);
  assert.deepEqual(gameReading({ ...game, total_seconds: 137 }, rows), {
    chars: 77,
    lines: 4,
    speed: 2023,
  });
  assert.equal(gameReading({ ...game, chars_read: 0 }, rows), null);
});
