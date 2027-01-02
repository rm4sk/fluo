import test from "node:test";
import assert from "node:assert/strict";
import { trackingPatch, sessionRate, playable, startedStatus, steamBlocked, steamRoute } from "../src/playback.ts";

test("Time preferences honour v1.7.1 ranges, including zero and an empty edit", () => {
  assert.deepEqual(trackingPatch("idle_minutes", 0), { idle_minutes: 0 });
  assert.deepEqual(trackingPatch("idle_minutes", 61), { idle_minutes: 60 });
  assert.deepEqual(trackingPatch("min_seconds", 602), { min_seconds: 600 });
  assert.deepEqual(trackingPatch("grace", 1), { grace: 2 });
  assert.deepEqual(trackingPatch("grace", 9.6), { grace: 10 });
  assert.equal(trackingPatch("min_seconds", NaN), null);
});

test("Starting a game changes untouched drafts without overwriting a manually chosen status", () => {
  assert.equal(startedStatus(0, true), 1);
  assert.equal(startedStatus(0, false), 0);
  assert.equal(startedStatus(3, true), 3);
});

test("Session totals and rate respect the minimum tracked duration", () => {
  assert.equal(sessionRate(9, 30), null);
  assert.equal(sessionRate(10, 30), 10800);
  assert.equal(sessionRate(123, 42), 1229);
  assert.equal(sessionRate(123, 0), null);
});

test("Launch editor requires a game executable and rejects control characters", () => {
  const options = {
    exe: "bin/Novel.EXE",
    args: "--lang ja",
    wrapper: "",
    wrapper_args: "",
    working_dir: ".",
  };
  assert.ok(playable(options));
  assert.ok(!playable({ ...options, exe: ".../not-an-exe.cmd" }));
  assert.ok(!playable({ ...options, wrapper: "run.bat" }));
  assert.ok(!playable({ ...options, args: "arg\x00" }));
});

test("The Steam option is overridden when a launch tool or administrator rights are chosen", () => {
  const request = { locale_method: 0, wrapper: "  ", admin: false };
  assert.equal(steamBlocked(request), false);
  for (const change of [{ locale_method: 1 }, { wrapper: "run.exe" }, { admin: true }]) {
    assert.equal(steamBlocked({ ...request, ...change }), true);
  }
});

test("The Steam launch hint queries availability only for eligible store launches", () => {
  const request = { locale_method: 0, wrapper: "", admin: false, via_steam: true, steam_id: 42, args: "" };
  assert.equal(steamRoute(request), "client");
  assert.equal(steamRoute({ ...request, via_steam: false }), "direct");
  for (const change of [{ locale_method: 3 }, { wrapper: "tool.exe" }, { admin: true }]) {
    assert.equal(steamRoute({ ...request, ...change }), "blocked");
  }
  for (const steam_id of [0, -3, null, 2 ** 31, 4.3]) {
    assert.equal(steamRoute({ ...request, steam_id }), "invalid");
  }
  assert.equal(steamRoute({ ...request, args: "A".repeat(32766) }), "arguments");
  assert.equal(steamRoute({ ...request, args: "A".repeat(32766 - "-silent -applaunch 42 ".length) }), "client");
});

test("A registered Steam link can start a game but cannot pass custom arguments", () => {
  const game = { locale_method: 0, wrapper: "", admin: false, via_steam: true, steam_id: 42, args: "  " };
  assert.equal(steamRoute(game, "protocol"), "protocol");
  assert.equal(steamRoute({ ...game, args: "-windowed" }, "protocol"), "protocol_args");
  assert.equal(steamRoute({ ...game, args: "-windowed" }, "client"), "client");
  assert.equal(steamRoute(game, "unavailable"), "unavailable");
});

test("A Steam protocol registration cannot override a direct or invalid launch", () => {
  const game = { locale_method: 0, wrapper: "", admin: false, via_steam: true, steam_id: 42, args: "" };
  assert.equal(steamRoute({ ...game, via_steam: false }, "protocol"), "direct");
  assert.equal(steamRoute({ ...game, steam_id: -1 }, "protocol"), "invalid");
  assert.equal(steamRoute({ ...game, args: "a\0b" }, "protocol"), "arguments");
  for (const change of [{ locale_method: 1 }, { wrapper: "tool.exe" }, { admin: true }]) {
    assert.equal(steamRoute({ ...game, ...change }, "protocol"), "blocked");
  }
});
