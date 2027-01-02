import test from "node:test";
import assert from "node:assert/strict";
import { cachedSize, rememberSize, clearSizes } from "../src/disk.ts";

const game = {id: 42, folder: "C:/Games/Demo"};
const info = {game_bytes: 4096, roots: 1, skipped: 0, screenshot_bytes: 0};

test("a complete game measurement expires after half an hour, on relocation or on profile restore", () => {
  rememberSize(game, info, 0);
  assert.equal(cachedSize(game, 1799999), info);
  assert.equal(cachedSize({...game, id: 5}, 50), null);
  assert.equal(cachedSize(game, 1800000), null);
  rememberSize(game, info, 0);
  assert.equal(cachedSize({...game, folder: "D:/Demo"}, 20), null);
  assert.equal(cachedSize(game, 50), null);
  rememberSize(game, info, 0);
  clearSizes();
  assert.equal(cachedSize(game, 50), null);
});

test("reruns invalidate old totals even when cancelled or incomplete", () => {
  rememberSize(game, info, 0);
  rememberSize(game, null, 2);
  assert.equal(cachedSize(game, 3), null);
  rememberSize(game, {...info, skipped: 1}, 5);
  assert.equal(cachedSize(game, 6), null);
});
