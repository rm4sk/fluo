import test from "node:test";
import assert from "node:assert/strict";
import { groupCast, groupTags, initials, facts, traits } from "../src/characters.ts";
import { translationRequest } from "../src/translation.ts";

test("Search checks original names, aliases and actors while maintaining role order", () => {
  const a = {
    id: "c2",
    role: "side",
    name: "Nina",
    aliases: ["Sunny"],
    voices: [{ name: "Voice Artist" }],
  };
  const b = { id: "c1", role: "main", name: "Anna Lee", original: "アンナ", aliases: [], voices: [] };
  const rows = [a, b];
  assert.deepEqual(
    groupCast(rows, "").map((g) => g.entries[0].id),
    ["c1", "c2"],
  );
  for (const s of ["nina", " SUNNY ", "artist"]) assert.deepEqual(groupCast(rows, s)[0].entries, [a]);
  assert.deepEqual(groupCast(rows, "アンナ")[0].entries, [b]);
  assert.equal(groupCast(rows, "Unknown").length, 0);
  assert.equal(initials(b.name), "AL");
  assert.equal(initials("𠮷野"), "𠮷野");
});
test("Character facts use dates without timezone shifts and group distinct trait labels", () => {
  const person = { birthday: [8, 12], age: 23, blood: "ab", sex: "f", height: 170, weight: null };
  assert.ok(facts(person).some(([k, v]) => k === "День рождения" && v === "12 августа"));
  assert.ok(facts(person).some(([k, v]) => k === "Группа крови" && v === "AB"));
  assert.ok(facts(person).every(([, v]) => !v.includes("null")));
  const calm = { group: "Personality", name: "Calm", spoiler: 0 };
  assert.deepEqual(traits([calm, calm, { ...calm, name: "Smart", spoiler: 1 }]), [
    ["Характер", "Calm, Smart ⚠"],
  ]);
});
test("Tag sections sort by weight and translation never submits character text through IPC", () => {
  const list = groupTags([
    { name: "Magic", category: "cont", rating: 1.2 },
    { name: "Friends", category: "cont", rating: 2.4 },
  ]);
  assert.equal(list[0].entries[0].name, "Friends");
  assert.deepEqual(
    translationRequest(
      { id: 42, vndb_id: "v7", character: "c3", spoilers: true, text: "private" },
      "t",
      true,
    ),
    { game: 42, vn: "v7", character: "c3", spoilers: true, token: "t", auto: false },
  );
});
