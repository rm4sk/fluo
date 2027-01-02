import test from "node:test";
import assert from "node:assert/strict";
import { algorithms, problem, status, saveMode, describeProfile } from "../src/scaling.ts";

test("the editor accepts fullscreen or a complete size and all eight renderer algorithms", () => {
  const full = { TargetWidth: 0, TargetHeight: 0, Sharpness: 0.3 };
  assert.equal(algorithms.length, 8);
  assert.equal(new Set(algorithms.map((item) => item.id)).size, 8);
  assert.equal(problem(full), "");
  assert.equal(problem({ ...full, TargetWidth: 1920, TargetHeight: 1080 }), "");
  for (const [TargetWidth, TargetHeight] of [
    [640, 0],
    [0, 480],
    [undefined, 600],
    [1.5, 2],
    [-1, 2],
    [20000, 900],
  ])
    assert.ok(problem({ ...full, TargetWidth, TargetHeight }));
});
test("editing from a game always preserves a shared profile", () => {
  assert.deepEqual(saveMode(42), { kind: "individual", game: 42 });
  assert.deepEqual(saveMode(null), { kind: "edit" });
  assert.deepEqual(saveMode(null, "  Облака  "), { kind: "copy", name: "Облака" });
  assert.match(describeProfile({ name: "Sample", game: 42, id: 4 }, 1), /игры/);
  assert.match(describeProfile({ name: "First", game: null, id: 1 }, 1), /умолчанию/);
});
test("status presents actual dimensions and pause without placeholder telemetry", () => {
  const info = { algorithm: "anime4k_m", dstWidth: 1800, dstHeight: 1080, captureMethod: "wgc" };
  assert.equal(status({ active: false }), "");
  assert.match(status({ active: true, info }), /Anime4K.*1800 × 1080.*WGC/);
  assert.match(status({ active: true, paused: true, info }), /паузе/);
});
