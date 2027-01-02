import test from "node:test";
import { validOverlayDelay, overlayHint } from "../src/shortcuts.ts";
test("Overlay hints use the configured shortcut and skip disabled shortcuts", () => {
  assert.ok(validOverlayDelay(1) && validOverlayDelay(60));
  assert.ok(!validOverlayDelay(0) && !validOverlayDelay(2.5) && !validOverlayDelay(61));
  const controls = { enabled: true, keys: { ToggleOverlay: { key: 79, enabled: true, modifiers: 3 } } };
  assert.match(overlayHint(controls), /Ctrl \+ Alt \+ O/);
  assert.doesNotMatch(overlayHint({ ...controls, enabled: false }), /Ctrl/);
});
import assert from "node:assert/strict";
import { readChord, chordLabel, conflict, warning, suggestion } from "../src/shortcuts.ts";

test("Physical keys survive Russian layout and the C# modifier order", () => {
  const s = readChord({ code: "KeyS", key: "ы", ctrlKey: true, altKey: true });
  assert.deepEqual(s, { key: 83, modifiers: 3, enabled: true });
  assert.equal(chordLabel(s), "Ctrl + Alt + S");
  assert.equal(chordLabel(readChord({ code: "F24", shiftKey: true })), "Shift + F24");
  assert.equal(chordLabel(readChord({ code: "Numpad0", metaKey: true })), "Win + Num0");
  assert.equal(readChord({ code: "ControlLeft" }), null);
  assert.equal(chordLabel({ key: 0, modifiers: 0, enabled: true }), "Не назначено");
});
test("Overlapping active shortcuts are rejected while inactive and unassigned ones do not collide", () => {
  const key = { key: 83, modifiers: 3, enabled: true };
  const keys = { Screenshot: key, MinimizeGame: { ...key } };
  assert.match(conflict(keys), /Свернуть игру/);
  keys.MinimizeGame.enabled = false;
  assert.equal(conflict(keys), "");
  assert.ok(warning({ key: 115, modifiers: 1, enabled: true }));
  assert.ok(warning({ key: 13, modifiers: 0, enabled: true }));
  assert.equal(warning(key), "");
  assert.equal(suggestion("{game}_", "Лето: 旅", "png"), "Лето_ 旅_2026-01-02_12-34-56.png");
});
