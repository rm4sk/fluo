import test from "node:test";
import assert from "node:assert/strict";
import {
  completeCatalog,
  gameEdit,
  editPayload,
  mergeDraft,
  draftConflicts,
  hasChanges,
  categoryVisible,
  hasSteamApp,
  byGroup,
  selectGames,
  lotteryPool,
} from "../src/catalog.ts";

const now = Date.parse("2026-01-31T12:00:00Z");
test("Empty catalog metadata shares a read-only default without changing linked games or drafts", () => {
  const linked = { sensitive: true, rating: 87, search: ["別名"] };
  const catalog = { games: [{ title: "One" }, { title: "Two" }, { metadata: linked }] };
  completeCatalog(catalog);
  const [a, b, c] = catalog.games;
  assert.equal(a.metadata, b.metadata);
  assert.equal(a.metadata.sensitive, false);
  assert.equal(a.metadata.rating, null);
  assert.throws(() => { a.metadata.tags.push("changed"); }, TypeError);
  assert.throws(() => { b.metadata.rating = 3; }, TypeError);
  assert.equal(c.metadata, linked);
  assert.equal(gameEdit(a).genres, "");
  assert.equal(gameEdit(b).translator, "");
});

test("Steam category and library action require a positive 32-bit Steam app ID", () => {
  for (const steam_id of [0, null, -1, 0x100000000, 1.5, "12", NaN, undefined]) {
    assert.equal(hasSteamApp({ steam_id }), false);
    assert.equal(byGroup({ steam_id }, "steam", now), false);
  }
  for (const steam_id of [1, 0xffffffff]) {
    assert.equal(hasSteamApp({ steam_id }), true);
    assert.equal(byGroup({ steam_id }, "steam", now), true);
  }
});
const base = {
  favorite: false,
  folder: "C:/Games",
  added: "2025-01-01",
  last_played: null,
  status: 0,
  vndb_id: null,
  steam_id: null,
  metadata: { search: [], rating: null, released: null },
  rating: null,
};
const games = [
  {
    ...base,
    id: 1,
    title: "A",
    favorite: true,
    folder: "C:/Игры/夜",
    last_played: "2025-10-10",
    added: "2026-01-01T12:00:00Z",
    rating: 8,
    total_seconds: 20,
    metadata: { search: ["夏", "Студия"], rating: 85, released: "2013" },
  },
  {
    ...base,
    id: 2,
    title: "B",
    last_played: "2025-11-10",
    added: "2026-01-20",
    steam_id: 8,
    identify_state: 2,
    rating: 7,
    total_seconds: 20,
    metadata: { search: [], rating: 87, released: "2009-04" },
  },
  { ...base, id: 3, title: "C", missing: true, total_seconds: 90 },
];
const ids = (result) => result.map((g) => g.id);
function select(group, query = "", sort = "Title", descending = false) {
  return ids(selectGames(games, group, query, { sort, descending }, [1, 3], now));
}

test("Search by path, alias, developer and active category", () => {
  assert.deepEqual(select("fav", "  стуДия "), [1]);
  assert.deepEqual(select("all", "夏"), [1]);
  assert.deepEqual(select("all", "игры"), [1]);
  assert.deepEqual(select("steam", "夏"), []);
  assert.deepEqual(select("review"), [2]);
  assert.deepEqual(select("missing"), [3]);
  assert.deepEqual(select("c1"), [1, 3]);
  assert.equal(byGroup(games[0], "s0", now), true);
});

test("Recent and added order by date with a 30-day inclusive boundary", () => {
  assert.deepEqual(select("recent"), [2, 1]);
  assert.deepEqual(select("added"), [2, 1]);
  assert.equal(byGroup(games[0], "added", now + 1), false);
});

test("Missing ratings and dates come last, ties use the title", () => {
  assert.deepEqual(select("all", "", "UserRating"), [2, 1, 3]);
  assert.deepEqual(select("all", "", "VndbRating", true), [2, 1, 3]);
  assert.deepEqual(select("all", "", "Year", true), [1, 2, 3]);
  assert.deepEqual(select("all", "", "LastPlayed"), [1, 2, 3]);
  assert.deepEqual(select("all", "", "Added"), [3, 1, 2]);
  assert.deepEqual(select("all", "", "Playtime", true), [3, 1, 2]);
  assert.deepEqual(select("all", "", "Title", true), [3, 2, 1]);
  assert.deepEqual(ids(games), [1, 2, 3]);
});

test("Lottery honors the visible list only on a nonempty library page", () => {
  assert.deepEqual(ids(lotteryPool("library", games, [games[1]])), [2]);
  assert.deepEqual(ids(lotteryPool("library", games, [])), [1, 2, 3]);
  assert.deepEqual(ids(lotteryPool("stats", games, [games[1]])), [1, 2, 3]);
});
test("The all category stays visible, an explicit override wins, and an empty active category stays", () => {
  assert.equal(categoryVisible("all", 0, "fav", { all: false }), true);
  assert.equal(categoryVisible("fav", 0, "all", {}), false);
  assert.equal(categoryVisible("fav", 0, "fav", {}), true);
  assert.equal(categoryVisible("fav", 3, "all", {}), true);
  assert.equal(categoryVisible("fav", 3, "fav", { fav: false }), false);
  assert.equal(categoryVisible("fav", 0, "all", { fav: true }), true);
});
test("Only changed manual fields are sent, including explicit clears", () => {
  const g = {
    ...games[0],
    metadata: { ...games[0].metadata, manual_translator: "Team", custom_genres: ["One", "Two"] },
  };
  const edit = gameEdit(g);
  assert.equal(hasChanges(g, edit), false);
  edit.notes = "Note";
  assert.equal(editPayload(g, edit).genres, undefined);
  assert.equal(editPayload(g, edit).translator, undefined);
  edit.genres = " Trial \ntrial\n 新 ";
  edit.translator = "";
  edit.title = "New";
  const payload = editPayload(g, edit);
  assert.deepEqual(payload.genres, { before: ["One", "Two"], after: ["Trial", "新"] });
  assert.deepEqual(payload.translator, { before: "Team", after: "" });
  assert.deepEqual(payload.title, { before: g.title, after: "New" });
});

test("A draft sends just the changed fields including a cleared score", () => {
  const game = games[0];
  const draft = gameEdit(game);
  draft.notes = "Keep";
  assert.deepEqual(editPayload(game, draft), { notes: { before: "", after: "Keep" } });
  draft.rating = undefined;
  assert.deepEqual(editPayload(game, draft).rating, { before: 8, after: null });
});

test("A refresh adopts new values only where the draft is untouched", () => {
  const before = gameEdit(games[0]);
  const mine = { ...before, title: "My title", notes: "Typed", rating: undefined };
  const updated = { ...before, title: "VN", favorite: false, status: 3, rating: 7 };
  const next = mergeDraft(mine, before, updated);
  assert.deepEqual(next, { ...mine, status: 3, favorite: false });
  assert.equal(mine.status, 0);
  assert.deepEqual(draftConflicts(mine, before, updated), ["title", "rating"]);
  assert.deepEqual(draftConflicts(mine, updated, updated, ["title", "rating"]), ["title", "rating"]);
  assert.deepEqual(draftConflicts({ ...mine, title: updated.title }, updated, updated, ["title"]), []);
  assert.equal(mergeDraft(mine, before, { ...before, title: mine.title }).notes, "Typed");
});
