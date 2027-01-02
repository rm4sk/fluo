import test from "node:test";
import assert from "node:assert/strict";
import { facets, emptyFilters, filterLibrary, compileFilters, retainAvailable } from "../src/filters.ts";
import { selectGames } from "../src/catalog.ts";

const novel = {
  id: 1,
  title: "Summer",
  folder: "C:/Summer",
  rating: 7,
  total_seconds: 5400,
  favorite: true,
  metadata: {
    search: ["Summer"],
    genres: ["Drama", "Story"],
    tags: ["Night", "Rain"],
    developers: ["Studio"],
    translators: ["Team"],
    released: "2017-05",
    rating: 85,
  },
};
const games = [
  novel,
  {
    ...novel,
    id: 2,
    title: "Winter",
    favorite: false,
    metadata: { ...novel.metadata, genres: ["Drama"], tags: ["Night"], translators: ["TEAM"] },
  },
  {
    ...novel,
    id: 3,
    title: "Spring",
    rating: null,
    metadata: {
      ...novel.metadata,
      tags: [],
      genres: [],
      released: null,
      rating: null,
      developers: [],
      translators: [],
    },
  },
];
function filter(input) {
  return filterLibrary(games, compileFilters({ ...emptyFilters(), ...input })).map((g) => g.id);
}
test("Filters intersect, respect exact boundaries and compose with collections and search", () => {
  const values = {
    ...emptyFilters(),
    genres: ["Drama", "Story"],
    tags: ["Night", "Rain"],
    developer: "Studio",
    translator: "tEaM",
    yearFrom: "2017",
    yearTo: "2017",
    hoursFrom: "1,5",
    hoursTo: "1.50",
    vndb: 8.5,
    user: 7,
    favorite: true,
  };
  const query = compileFilters(values);
  assert.equal(query.count, 13);
  assert.deepEqual(filter(values), [1]);
  assert.deepEqual(filter({ tags: ["Night", "Rain"] }), [1]);
  assert.deepEqual(filter({ translator: "Team" }), [1, 2]);
  assert.deepEqual(filter({ developer: "studio" }), []);
  assert.deepEqual(filter({ favorite: true }), [1, 3]);
  const subset = filterLibrary(games, query);
  assert.deepEqual(selectGames(subset, "c1", "Summer", { sort: "Title" }, [2], 0), []);
  assert.deepEqual(selectGames(subset, "all", "Autumn", { sort: "Title" }, [], 0), []);
});
test("Missing years and ratings cannot pass a range, zero hours is active, comma is decimal", () => {
  assert.deepEqual(filter({ yearTo: "2017" }), [1, 2]);
  assert.deepEqual(filter({ user: 7.5 }), []);
  assert.deepEqual(filter({ vndb: 8.5 }), [1, 2]);
  assert.deepEqual(filter({ vndb: 9 }), []);
  assert.deepEqual(filter({ hoursTo: "0" }), []);
  assert.deepEqual(filter({ hoursTo: "1,49" }), []);
  assert.deepEqual(filter({ hoursFrom: "oops", yearTo: " " }), [1, 2, 3]);
  assert.equal(compileFilters(emptyFilters()).count, 0);
});
test("Group and sort choices by prevalence, dedupe translators and discard invisible selections", () => {
  const list = facets(games);
  assert.deepEqual(list.genres, [
    ["Drama", 2],
    ["Story", 1],
  ]);
  assert.deepEqual(list.tags, [
    ["Night", 2],
    ["Rain", 1],
  ]);
  assert.deepEqual(list.translators, ["Team"]);
  const selection = retainAvailable(
    { ...emptyFilters(), translator: "team", developer: "Other", tags: ["Rain", "Gone"] },
    list,
  );
  assert.equal(selection.translator, "Team");
  assert.equal(selection.developer, "");
  assert.deepEqual(selection.tags, ["Rain"]);
});
