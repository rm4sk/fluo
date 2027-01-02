import test from "node:test";
import assert from "node:assert/strict";
import { editedGames, editorTarget, nextEditor, noteFor, releaseNote } from "../src/unsaved.ts";
import { gameEdit } from "../src/catalog.ts";

test("the shortcut returns to the unsaved field and prioritizes a separate VNDB note", () => {
  const saved = gameEdit();
  for (const [field, tab] of [["title", "info"], ["translator", "info"], ["genres", "genres"], ["review", "info"], ["notes", "info"]]) {
    const mine = { ...saved, [field]: "changed" };
    assert.deepEqual(editorTarget(saved, mine, false), { tab, field });
    assert.deepEqual(editorTarget(saved, mine, true), { tab: "description", field: "vn-note" });
  }
  assert.deepEqual(editorTarget(saved, { ...saved, favorite: true }, false), { tab: "description", field: "save" });
});

test("the draft shortcut visits each edited game once in a stable order", () => {
  assert.deepEqual(editedGames([], [], undefined), []);
  assert.equal(nextEditor([], 4), undefined);
  const games = editedGames([14, 2], [4, 14], 4);
  assert.deepEqual(games, [2, 4, 14]);
  assert.deepEqual(editedGames([2, 4], [4, 14], 14), games);
  assert.equal(nextEditor(games), 2);
  assert.equal(nextEditor(games, 4), 14);
  assert.equal(nextEditor(games, 14), 2);
  assert.equal(nextEditor(games, 1), 2);
  assert.equal(nextEditor([4], 4), 4);
});

test("a VNDB note follows its game and binding even across a pending save", () => {
  const cache = new Map();
  const first = noteFor(cache, 3, "v1");
  assert.equal(cache.size, 0);
  Object.assign(first, { original: "before", draft: "mine", conflict: "other", busy: true });
  cache.set(3, first);
  assert.equal(noteFor(cache, 3, "v1"), first);
  assert.equal(noteFor(cache, 3, "v2").draft, "");
  assert.equal(noteFor(cache, 4, "v1").original, null);
  const next = noteFor(cache, 3, "v2");
  cache.set(3, next);
  releaseNote(cache, 3, first);
  assert.equal(cache.get(3), next);
  releaseNote(cache, 3, next);
  assert.equal(cache.size, 0);
});
