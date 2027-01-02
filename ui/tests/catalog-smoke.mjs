// Optional Windows smoke test. Run after building the UI, with playwright
// available to Node. A second dist directory enables an alternating comparison.
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";

const { chromium } = createRequire(import.meta.url)("playwright");
const origin = "https://library.invalid";
const folders = [fileURLToPath(new URL("../dist", import.meta.url))];
if (process.argv[2]) folders.push(resolve(process.argv[2]));

function fixture() {
  const count = 5000;
  const games = Array.from({ length: count }, (_, i) => ({
    id: i + 1, title: "Лето 旅 " + String(i + 1).padStart(5, "0"),
    folder: "Z:\\Test\\Game " + (i + 1), exe: "demo.exe", notes: null, review: null,
    favorite: i % 19 === 0, hidden: false, status: i % 6, total_seconds: 300, chars_read: 420,
    added: "2025-01-01T10:00:00Z", last_played: i === 0 ? new Date().toISOString() : null,
    last_session_seconds: i === 0 ? 125 : 0, steam_id: null, vndb_id: i === 1 ? "v2" : null,
    identify_state: 0, rating: null, missing: false, cover: null, custom_cover: false,
    custom_banner: false, banner: null,
    metadata: {
      sensitive: false, rating: null, released: null, search: ["Synonym " + (i + 1)],
      manual_translator: null, custom_genres: [], genres: [], tags: [], developers: [], translators: [],
    },
  }));
  const sessions = Array.from({ length: 10 * count }, (_, i) => ({
    id: i + 1, game_id: 1 + (i % count), start: "2025-01-01T12:00:00Z",
    end: "2025-01-01T12:00:30Z", seconds: 30, chars_read: 42, lines_read: 3, state: 1,
  }));
  const collections = Array.from({ length: 50 }, (_, i) => ({
    id: i + 1, name: "Набор " + (i + 1), games: games.filter(g => (g.id - 1) % 50 === i).map(g => g.id),
  }));
  games[2].steam_id = 123;
  games[2].metadata.developers = ["Studio 旅", "Other"];
  games[2].metadata.released = "2022-01-03";
  games[2].metadata.rating = 85.6;
  games[2].rating = 9;
  games[3].missing = true;
  games[4].identify_state = 2;
  window.libraryActions = [];
  window.steamMethod = "client";
  const options = {
    sort: "Title", descending: false, show_hidden: false, categories: {}, split_filters: true,
    show_ero_tags: false, hide_spoiler_tags: true, compact: false, grid: true, width: 180, blur: true,
  };
  let callback = 0;
  const appearance = { language: "ru", theme: "Lagoon", animations: false, font: "System" };
  window.sessionQueries = [];
  window.castQueries = [];
  window.syncQueries = [];
  window.resumed = [];
  window.rechecked = [];
  window.listRemovals = [];
  window.syncActivity = [];
  window.editSignals = [];
  window.__TAURI_INTERNALS__ = {
    metadata: { currentWindow: { label: "main" }, currentWebview: { label: "main" } },
    transformCallback() { return ++callback; },
    unregisterCallback() {},
    async invoke(command, args) {
      switch (command) {
        case "read_art": return window.art.read(args.game);
        case "steam_client": return { method: window.steamMethod };
        case "open_game_vndb":
        case "game_window":
        case "open_game_steam":
          window.libraryActions.push([args.action ?? command, args.game]);
          return;
        case "play":
          window.libraryActions.push([command, args.game]);
          return new Promise(resolve => { window.stopSample = () => resolve(true); });
        case "mark_unsaved_edits":
          window.editSignals.push(args);
          return;
        case "snapshot": {
          if (window.art) {
            for (const game of games.slice(0, 100)) {
              game.cover = "sample.png";
              game.metadata.sensitive = true;
              game.custom_cover = game.id === 4;
            }
          }
          const scope = args?.scope;
          if (scope != null) window.sessionQueries.push(scope);
          if (scope?.game && window.failDetail) {
            window.failDetail = false;
            throw new Error("Cannot read sessions");
          }
          if (scope?.game && window.delayDetail) {
            window.delayDetail = false;
            await new Promise(resolve => { window.completeDetail = resolve; });
          }
          const rows = scope === "none" ? [] : scope?.game ? sessions.filter(s => s.game_id === scope.game) : sessions;
          const value = structuredClone({
            library: { games, sessions: rows, collections, profiles: [] }, profile: "preview",
            options, appearance,
            resumable: [], stats: { months: 12, top_genres: 10, include_hidden: false },
            tracking: {}, tools: {}, reader: {}, reading_enabled: false,
          });
          delete value.library.games[100].metadata;
          if (!window.start) window.start = performance.now();
          return value;
        }
        case "set_language": appearance.language = args.language; return;
        case "appearance": Object.assign(appearance, args); return;
        case "membership": {
          if (window.denyMembership) {
            window.denyMembership = false;
            throw new Error("Sample collection busy");
          }
          const target = collections.find(c => c.id === args.collection);
          target.games = target.games.filter(id => id !== args.game);
          if (args.add) target.games.push(args.game);
          return;
        }
        case "library_options": Object.assign(options, JSON.parse(JSON.stringify(args.options))); return;
        case "scan_options": return { roots: ["Z:\\Test"], excluded: [], depth: 3, startup: false, minutes: 0 };
        case "scan_library": {
          const checked = window.scanCount ?? 5000;
          const rows = Array.from({ length: checked }, (_, i) => ({
            title: "Тест " + (i + 1), folder: "Z:\\Test\\Novel " + i, previous: null, action: "add",
            engine: "Test", steam_id: null, suggested: 0,
            candidates: ["demo.exe", "play.exe"].map(relative => ({ relative, size: 10, score: 0, reasons: [] })),
          }));
          return { rows, checked, known: 0, steam: { review: [] }, unreadable: [] };
        }
        case "cancel_scan": return;
        case "apply_scan": window.scanPicks = structuredClone(args.choices); return args.choices.length;
        case "vndb_status": return { prefs: {}, pending: 0, failed: 0 };
        case "start_vndb_queue": return { done: 0, total: 0 };
        case "check_scheduled_backup": return { enabled: false };
        case "check_official_release": return null;
        case "reset_vn_sync":
          if (args.mode === "recheck") {
            window.rechecked.push(args);
            return;
          }
          window.resumed.push(args);
          if (window.resumed.length === 1) throw Error("Sample busy");
          return;
        case "vn_account_status":
          return window.resumed.length === 2
            ? {id:"u41",stored:true,invalid:false,read:true,write:true}
            : {id:null,stored:false,invalid:false,read:false,write:false};
        case "remove_vn_from_list":
          window.listRemovals.push(args);
          if (window.listRemovals.length === 1) return false;
          if (window.listRemovals.length === 2) throw Error("Rejected by test service");
          return true;
        case "vn_sync_summary":
          if (window.listRemovals.length === 3) return {removed:true,unconfirmed:!!window.uncertain,fields:{},last:null};
          if (window.resumed.length === 2) return {
            removed:false, last:null, fields:{ status:"unknown", vote:"unknown", notes:"unknown" },
          };
          window.syncQueries.push(args);
          if (window.syncQueries.length === 1) throw Error("Sample read error");
          if (window.syncQueries.length === 3 && window.rechecked.length) return {
            removed:false, last:null, fields:{status:"unknown", vote:"unknown", notes:"unknown"},
          };
          return window.syncQueries.length === 2
            ? { removed: false, last: "2025-01-01T10:00:00Z", fields: { status:"synced", vote:"failed", notes:"conflict" } }
            : { removed: true, last: null, fields: {} };
        case "vn_sync_activity":
          window.syncActivity.push(args);
          if (window.syncActivity.length === 1) throw Error("History busy");
          return [
            {time:"2026-03-15T00:00:00Z",action:"delete",ok:true},
            {time:"2026-03-14T00:00:00Z",action:"patch",ok:false},
            {time:"2026-03-13T00:00:00Z",action:"import",field:"vote",ok:true},
          ];
        case "vn_info": return null;
        case "vn_notes":
          window.noteQueries = (window.noteQueries ?? 0) + 1;
          window.noteEdits = [];
          return "Old";
        case "edit_vn_notes":
          window.noteEdits.push(args);
          if (window.noteEdits.length === 1) return "Imported";
          if (window.noteEdits.length === 2) return "";
          return null;
        case "vn_cast":
          window.castQueries.push(args);
          return {
            cached: true, current: true, hidden: 0, hiddenTags: 1,
            people: [{ id: "c30", name: "Demo", role: "main", aliases: [], traits: [], voices: [], spoiler: 0 }],
            tags: [
              { name: "Sample", category: "cont", id: "g8", rating: 1.5, spoiler: 0 },
              ...(args.spoilers ? [{ name: "Secret", category: "tech", id: "g9", rating: 2, spoiler: 1 }] : []),
            ],
          };
        case "screenshots": return [];
        case "statistics": return {
          activity: {
            count: sessions.length, chars: 2100000, lines: 150000, average_seconds: 30, speed: 5040,
            first_month: [2025, 1], months: [1500000, 0, 0], weekdays: [0, 0, 1500000, 0, 0, 0, 0],
          },
          games: count, seconds: 300 * count, played: count, linked: 0, screenshots: 0,
          average_rating: null, rated: 0, ratings: Array(10).fill(0), years: {},
          by_status: Array.from({ length: 6 }, (_, index) => games.filter(g => g.status === index).length),
          top_games: [[1, 300]], genres: [], genre_seconds: [], developers: [], tags: [],
        };
        case "disk_usage": return { game_bytes: 0, screenshot_bytes: 0, roots: 0, skipped: 0 };
        default: return false;
      }
    },
  };
  const observer = new MutationObserver(() => {
    if (window.start && document.querySelector(".card-wrap")) {
      window.rendered = performance.now() - window.start;
      observer.disconnect();
    }
  });
  observer.observe(document, { childList: true, subtree: true });
}

async function checkArtwork(page) {
  // A separate library run exercises real IntersectionObserver and image decoding.
  await page.addInitScript(() => {
    const canvas = document.createElement("canvas");
    canvas.width = canvas.height = 2;
    const bytes = Uint8Array.from(atob(canvas.toDataURL().split(",")[1]), c => c.charCodeAt(0));
    const art = window.art = { calls: [], waiting: [], urls: new Set(), created: 0, hold: true };
    const create = URL.createObjectURL.bind(URL);
    const revoke = URL.revokeObjectURL.bind(URL);
    URL.createObjectURL = blob => {
      const url = create(blob);
      art.urls.add(url);
      art.created++;
      return url;
    };
    URL.revokeObjectURL = url => {
      art.urls.delete(url);
      revoke(url);
    };
    art.read = async id => {
      art.calls.push(id);
      if (art.hold) await new Promise(resolve => art.waiting.push(resolve));
      if (art.bad && id === 1) throw new Error("Missing file");
      if (art.bad && id === 2) return new Uint8Array([0xff, 0x00]).buffer;
      return bytes.slice().buffer;
    };
  });
  await page.setViewportSize({ width: 1280, height: 720 });
  await page.reload();
  const search = page.locator(".search input");
  const cover = id => page.locator('[data-game-id="' + id + '"] .cover');
  await page.waitForFunction(() => window.art.waiting.length >= 4);
  await search.fill("sYnOnYm 5000");
  await page.locator('.card-wrap[aria-setsize="1"] [data-game-id="5000"]').waitFor();
  const held = await page.evaluate(async () => {
    const art = window.art;
    art.hold = false;
    art.waiting.splice(0).forEach(done => done());
    await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
    art.bad = true;
    return { calls: art.calls.length, created: art.created };
  });
  assert.equal(held.created, 0, "A removed cover created a stale object URL");
  assert.equal(held.calls, 4, "Discard queued reads when switching to another search result");
  await search.fill("");
  for (const id of [1, 2]) await cover(id).locator('[aria-label="Изображение недоступно"]').waitFor();
  await cover(3).locator("img.blurred").waitFor();
  assert.ok(await cover(4).locator("img:not(.blurred)").count());
  await page.evaluate(() => {
    window.art.bad = false;
    document.querySelector("main").scrollTop = 650;
  });
  // Offscreen, yet still mounted in the overscan area.
  await page.waitForFunction(() => document.querySelector('[data-game-id="3"] .fallback'));
  assert.equal(await cover(1).count(), 1);
  await page.locator("main").evaluate(node => { node.scrollTop = 0; });
  for (const id of [1, 2, 3, 4]) {
    const image = cover(id).locator("img");
    await image.waitFor();
    assert.equal(await image.evaluate(async el => { await el.decode(); return el.naturalWidth; }), 2);
  }
  await page.locator("main").evaluate(node => { node.scrollTop = node.scrollHeight; });
  await page.locator('[data-game-id="5000"]').waitFor();
  await page.waitForFunction(() => window.art.urls.size === 0);
}

async function checkLibraryActions(page) {
  const toolbar = page.locator(".catalog-header");
  const mode = async (label, selector) => {
    await toolbar.getByRole("button", { name: label, exact: true }).click();
    await page.locator(selector).first().waitFor();
    // A jump from the last row to the top must not restore the old grid anchor.
    await page.locator("main").evaluate(async node => {
      await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
      node.scrollTop = node.scrollHeight;
      await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
    });
    await page.locator('.card-wrap[aria-posinset="5000"] ' + selector).waitFor();
    await page.locator("main").evaluate(node => {
      node.scrollTop = 0;
    });
    await page.locator('.card-wrap[aria-posinset="1"] ' + selector).waitFor();
  };
  const entry = index => page.locator('.card-wrap[aria-posinset="' + index + '"]');
  const matched = entry(3);
  const missing = entry(4);
  const unknown = entry(5);
  await mode("Сетка", ".tile");
  await matched.hover();
  const play = matched.locator(".quick-play");
  await play.waitFor({ timeout: 3000 });
  assert.equal(await play.getAttribute("aria-label"), "Играть · Лето 旅 00003");
  const steam = matched.getByRole("button", { name: /Открыть в Steam/ });
  const vndb = entry(2).getByRole("button", { name: /Открыть на VNDB/ });
  await vndb.waitFor({ timeout: 3000 });
  await entry(2).hover();
  await vndb.click();
  await matched.hover();
  assert.deepEqual(await page.evaluate(() => window.libraryActions.splice(0)), [["open_game_vndb", 2]]);
  for (const method of ["unavailable", "protocol", "client"]) {
    await page.evaluate(value => {
      window.steamMethod = value;
      window.dispatchEvent(new Event("focus"));
    }, method);
    await page.waitForFunction(disabled =>
      document.querySelector('.card-wrap[aria-posinset="3"] .steam-link').disabled === disabled,
      method === "unavailable");
    if (method === "unavailable") assert.equal(await steam.getAttribute("title"), "Клиент Steam не найден");
  }
  await matched.getByRole("button", { name: /Открыть в Steam/ }).click();
  assert.deepEqual(await page.evaluate(() => window.libraryActions), [["open_game_steam",3]]);
  assert.ok(await unknown.getByRole("button", { name: /Проверить VNDB/ }).count());
  await play.click();
  await page.waitForFunction(() => !!window.stopSample);
  assert.equal(await play.getAttribute("aria-label"), "Перейти к игре · Лето 旅 00003");
  assert.ok(await toolbar.isVisible());
  await mode("Список", ".game-row");
  assert.deepEqual(await page.locator(".catalog-columns [data-column]").allInnerTexts(),
    ["Название", "Статус", "Время", "Последний запуск", "VNDB", "Моя"]);
  assert.equal(await matched.locator(".subtitle").innerText(), "Studio 旅 · 2022");
  assert.match(await entry(1).locator(".last-played").innerText(), /^сегодня, /);
  assert.equal(await matched.locator(".last-played").innerText(), "—");
  assert.deepEqual(await matched.locator(".rating").allInnerTexts(), ["8,56", "9,0"]);
  assert.equal(await missing.locator(".quick-play").getAttribute("aria-label"), "Укажите новую папку игры · Лето 旅 00004");
  assert.equal(await missing.locator(".quick-play").isDisabled(), true);
  await matched.locator(".quick-play").click();
  assert.deepEqual(await page.evaluate(() => window.libraryActions),
    [["open_game_steam",3],["play",3],["RestoreGame",3]]);
  await page.evaluate(() => window.stopSample());
  await page.waitForFunction(() => !document.querySelector('.card-wrap[aria-posinset="4"] .quick-play').disabled);
  assert.ok(await missing.getByText("Папка не найдена").isVisible());
  for (const width of [860, 1024, 1440]) {
    await page.setViewportSize({ width, height: 700 });
    const ok = await page.locator(".rows").evaluate(node => {
      const cards = [...node.querySelectorAll(".card-wrap")];
      return new Set(cards.map(el => el.getBoundingClientRect().height)).size === 1 &&
        cards.every(el => el.scrollWidth <= el.clientWidth + 1 &&
          el.querySelector(".quick-play").getBoundingClientRect().right <= el.querySelector(".more").getBoundingClientRect().left);
    });
    assert.ok(ok, "Row height or button overlap at " + width);
    const columns = await page.locator(".catalog-columns [data-column]").evaluateAll(headers =>
      headers.map(header => {
        const row = document.querySelector('.card-wrap[aria-posinset="3"] .' + header.dataset.column);
        if (!header.clientWidth && !row.clientWidth) return true;
        const a = header.getBoundingClientRect();
        const b = row.getBoundingClientRect();
        return Math.abs(a.x - b.x) < 1 && Math.abs(a.width - b.width) < 1;
      }));
    assert.ok(columns.every(Boolean), "Column alignment at " + width);
  }
  await missing.locator(".quick-play").click();
  await page.getByRole("dialog").first().waitFor();
  await page.keyboard.press("Escape");
  assert.deepEqual(await page.evaluate(() => window.libraryActions), [["open_game_steam",3],["play",3],["RestoreGame",3]]);
}

async function checkGridResize(page) {
  const size = page.getByRole("slider", { name: "Ширина обложки" });
  const main = page.locator("main");
  const wait = () => page.evaluate(async () => {
    await document.fonts.ready;
    for (let i = 0; i < 5; i++) await new Promise(resolve => requestAnimationFrame(resolve));
  });
  const resize = async width => {
    await page.setViewportSize({ width, height: 800 });
    await wait();
  };
  await resize(1280);
  const height = await main.evaluate(node => node.scrollHeight);
  await main.evaluate(node => { node.scrollTop = (node.scrollHeight - node.clientHeight) / 2; });
  await wait();
  const item = await main.evaluate(node => {
    const header = node.querySelector(".catalog-header").getBoundingClientRect();
    const cards = [...node.querySelectorAll(".card-wrap")];
    const row = cards.find(card => card.getBoundingClientRect().top >= header.bottom);
    return {
      index: row.getAttribute("aria-posinset"), y: row.getBoundingClientRect().top,
      top: node.scrollTop, extent: node.scrollHeight,
      heightCount: new Set(cards.map(el => el.getBoundingClientRect().height)).size,
    };
  });
  assert.equal(item.heightCount, 1, "Status text must not wrap into extra rows");
  assert.ok(Math.abs(item.extent - height) <= 1);
  const anchor = page.locator('.card-wrap[aria-posinset="' + item.index + '"] .tile');
  for (const width of [980, 1440, 900, 1280]) {
    await resize(width);
    const rect = await anchor.boundingBox({ timeout: 2000 });
    assert.ok(rect && Math.abs(rect.y - item.y) <= 2, JSON.stringify({ width, item, rect }));
  }
  assert.ok(Math.abs(await main.evaluate(node => node.scrollTop) - item.top) <= 1);
  await size.focus();
  await wait();
  assert.ok(Math.abs(await main.evaluate(node => node.scrollTop) - item.top) <= 1);
  await size.press("End");
  await wait();
  const bigger = await anchor.boundingBox({ timeout: 2000 });
  assert.ok(bigger && bigger.y >= 100 && bigger.y < 800);
  await size.press("Home");
  await wait();
  assert.ok(Math.abs(await main.evaluate(node => node.scrollTop) - item.top) <= 1);
  await main.evaluate(node => { node.scrollTop = 0; });
  await wait();
}

async function checkCatalogHeader(page) {
  const bar = page.locator(".catalog-header");
  const size = bar.getByRole("slider", { name: "Ширина обложки" });
  const shelf = page.locator(".shelf");
  const width = () => shelf.evaluate(node => node.style.getPropertyValue("--cover-width"));
  const count = bar.locator("h1 small");
  const box = page.locator(".search input");
  async function checkCovers(expected) {
    const layout = await shelf.evaluate(node => {
      const covers = [...node.querySelectorAll(".tile .art.cover")].map(el => el.getBoundingClientRect());
      const first = covers.filter(rect => rect.top === covers[0].top);
      return {
        shelf: node.getBoundingClientRect().width, columns: first.length,
        width: first[0].width, gap: first[1]?.left - first[0].right,
        overflow: node.scrollWidth - node.clientWidth,
      };
    });
    assert.ok(Math.abs(layout.width - expected) < 0.1, JSON.stringify(layout));
    assert.ok(layout.overflow <= 1);
    if (layout.columns > 1) assert.ok(Math.abs(layout.gap - 18) < 0.1);
    assert.equal(layout.columns, Math.max(1, Math.floor((layout.shelf + 18) / (expected + 18))));
  }
  await page.getByRole("button", { name: "Сетка", exact: true }).click();
  await shelf.waitFor();
  assert.equal(await size.count(), 1);
  assert.equal(await size.inputValue(), "180");
  await page.setViewportSize({ width: 1280, height: 800 });
  await checkCovers(180);
  assert.ok((await bar.locator("h1").innerText()).includes("Все игры"));
  assert.equal(await count.textContent(), "5000");
  await box.fill("sYnOnYm 5000");
  await page.locator('.card-wrap[aria-setsize="1"]').waitFor();
  assert.equal(await count.textContent(), "1");
  await box.fill("");
  await page.locator('.card-wrap[aria-setsize="5000"]').first().waitFor();
  const baseline = await page.evaluate(() => window.sessionQueries.length);
  await size.evaluate(node => {
    for (const value of ["240", "320"]) {
      node.value = value;
      node.dispatchEvent(new Event("input", { bubbles: true }));
    }
  });
  assert.equal(await width(), "320px");
  assert.equal(await page.evaluate(() => window.sessionQueries.length), baseline);
  await size.dispatchEvent("change");
  await page.waitForFunction(n => window.sessionQueries.length > n, baseline);
  for (const viewport of [900, 1024, 1280, 1440]) {
    await page.setViewportSize({ width: viewport, height: 900 });
    await checkCovers(320);
    assert.ok(await bar.evaluate(node => node.scrollWidth <= node.clientWidth + 1));
    assert.ok(await bar.locator("h1").evaluate(node => node.clientWidth >= 90));
    assert.equal(await size.isVisible(), viewport >= 1160);
  }
  await page.getByRole("button", { name: "Список", exact: true }).click();
  await page.locator(".game-row").first().waitFor();
  assert.equal(await size.count(), 0);
  await page.getByRole("button", { name: "Сетка", exact: true }).click();
  assert.equal(await size.inputValue(), "320");
  await size.press("Home");
  await page.waitForFunction(() => document.querySelector(".shelf")?.style.getPropertyValue("--cover-width") === "120px");
  await checkCovers(120);
  await checkGridResize(page);
  await page.getByRole("button", { name: "Список", exact: true }).click();
  await page.locator(".game-row").first().waitFor();
}

async function checkLibraryKeys(page) {
  const toolbar = page.locator(".catalog-header");
  const main = page.locator("main");
  const button = name => toolbar.getByRole("button", { name, exact: true });
  const active = n => page.locator('.card-wrap[aria-posinset="' + n + '"] :focus');
  const press = async (key, n) => {
    await page.keyboard.press(key);
    await active(n).waitFor({ timeout: 2500 });
    const [bar, card, port] = await Promise.all([toolbar.boundingBox(), active(n).boundingBox(), main.boundingBox()]);
    assert.ok(bar.y >= port.y && bar.y + bar.height <= card.y + 1);
    assert.ok(card.y < port.y + port.height);
  };
  await button("Сетка").click();
  await page.locator(".tile").first().focus();
  const columns = await page.locator(".shelf").evaluate(node => getComputedStyle(node).gridTemplateColumns.split(" ").length);
  assert.ok(columns > 1);
  await press("ArrowRight", 2);
  await press("ArrowDown", 2 + columns);
  await press("ArrowLeft", 1 + columns);
  await press("ArrowUp", 1);
  await press("End", 5000);
  await page.keyboard.press("Enter");
  await page.locator("#detail-tab-description").waitFor();
  await press("Alt+ArrowLeft", 5000);
  await button("Список").click();
  await page.locator(".game-row").first().focus();
  await press("ArrowDown", 2);
  await page.keyboard.press("PageDown");
  const position = await page.locator(".game-row:focus").evaluate(button =>
    Number(button.parentElement.getAttribute("aria-posinset")));
  assert.ok(position > 2 && position < 20);
  await press("PageUp", 2);
  await press("End", 5000);
  const heading = page.locator(".catalog-columns");
  await heading.waitFor();
  const header = await heading.boundingBox();
  const toolsBox = await page.locator(".catalog-header").boundingBox();
  assert.ok(header && toolsBox && header.y >= toolsBox.y + toolsBox.height - 2);
  await press("Home", 1);
  const first = await page.locator(".game-row:focus").boundingBox();
  assert.ok(first && first.y >= header.y + header.height - 1);
  await press("End", 5000);
  await button("Фильтры").click();
  await page.locator("#library-filters").waitFor();
  assert.equal(await main.evaluate(node => node.scrollTop), 0);
  await button("Фильтры").click();
}

async function checkLibrarySearch(page) {
  const box = page.locator(".search input");
  const clear = page.getByRole("button", { name: "Очистить поиск", exact: true });
  const result = page.locator(".card-wrap").first();
  const search = async text => {
    await box.fill(text);
    await box.press("Enter");
  };
  await page.getByRole("button", { name: "Настройки", exact: true }).first().click();
  await page.locator(".settings-index").waitFor();
  await page.keyboard.press("Control+f");
  await result.waitFor({ timeout: 3500 });
  assert.equal(await box.evaluate(node => node === document.activeElement), true);
  await search("旅 049");
  assert.equal(await result.getAttribute("aria-setsize"), "100");
  await page.keyboard.press("Control+f");
  assert.equal(await box.evaluate(node => node.selectionEnd - node.selectionStart), 5);
  await search("no such title");
  await page.getByText("Нет игр по выбранным условиям").waitFor();
  await box.press("Escape");
  assert.equal(await box.inputValue(), "");
  assert.equal(await box.evaluate(node => node === document.activeElement), false);
  assert.equal(await clear.count(), 0);
  await box.fill("sYnOnYm 5000");
  assert.equal(await result.getAttribute("aria-setsize"), "1");
  await box.dispatchEvent("keydown", { key: "Enter", isComposing: true });
  assert.equal(await result.getAttribute("aria-setsize"), "1");
  await box.press("Enter");
  await page.locator("#detail-tab-description").waitFor();
  assert.match(await page.locator("main h1").first().innerText(), /05000/);
  await box.click();
  await result.waitFor();
  assert.equal(await box.inputValue(), "sYnOnYm 5000");
  await clear.click();
  assert.equal(await box.inputValue(), "");
  assert.equal(await result.getAttribute("aria-setsize"), "5000");
  assert.equal(await box.evaluate(node => node === document.activeElement), true);
}

async function checkCatalogReturn(page) {
  const nav = name => page.getByRole("button", { name, exact: true });
  const main = page.locator("main");
  const scroll = () => main.evaluate(node => node.scrollTop);
  const expectOffset = async expected => {
    await page.waitForFunction(top =>
      Math.abs(document.querySelector("main").scrollTop - top) <= 1, expected, { timeout: 3000 });
  };
  await nav("Библиотека").click();
  let gridOffset;
  for (const [mode, selector] of [["Сетка", ".tile"], ["Список", ".game-row"]]) {
    // Activate without first scrolling the previous view back to its toolbar.
    await nav(mode).evaluate(button => button.click());
    await page.locator(selector).first().waitFor();
    await expectOffset(0);
    await main.evaluate(node => { node.scrollTop = node.scrollHeight; });
    const last = page.locator('.card-wrap[aria-posinset="5000"] ' + selector);
    await last.waitFor();
    const saved = await scroll();
    assert.ok(saved > 100000);
    const before = await last.boundingBox();
    await last.click();
    await page.getByRole("tab", { name: "Описание" }).waitFor();
    await expectOffset(0);
    if (mode === "Сетка") {
      gridOffset = saved;
      await page.keyboard.press("Alt+ArrowLeft");
    } else await nav("Библиотека").click();
    await expectOffset(saved);
    await last.waitFor();
    const after = await last.boundingBox();
    assert.ok(before && after && Math.abs(before.y - after.y) <= 2,
      JSON.stringify({ mode, before, after }));
    assert.ok(await last.evaluate(node => node.getBoundingClientRect().top < innerHeight));
  }
  await nav("Сетка").evaluate(button => button.click());
  await expectOffset(gridOffset);
  const search = page.locator(".search input");
  await search.fill("no such title");
  await page.getByText("Нет игр по выбранным условиям").waitFor();
  await search.fill("");
  await page.locator(".tile").first().waitFor();
  await expectOffset(0);
  await main.evaluate(node => { node.scrollTop = 5000; });
  await expectOffset(5000);
  await search.fill("旅 049");
  await expectOffset(0);
  await search.fill("");
  await nav("Список").click();
  await page.locator('.card-wrap[aria-posinset="1"] .game-row').waitFor();
  await expectOffset(0);
}

async function checkHistory(page) {
  const nav = name => page.getByRole("button", { name, exact: true }).click();
  const rows = page.locator(".history-row");
  const section = name => page.getByRole("tab", { name, exact: true });
  const description = section("Описание");
  const information = section("Информация");
  const history = section("История сессий");
  const shots = section("Скриншоты");
  assert.ok(await page.evaluate(() => window.sessionQueries.length > 0 && window.sessionQueries.every(q => q === "none")));
  await page.evaluate(() => { window.delayDetail = true; });
  await page.locator(".game-row").first().click();
  await page.waitForFunction(() => !!window.completeDetail);
  const totals = page.locator(".play-summary dd");
  assert.equal(await totals.nth(0).textContent(), "5 мин");
  assert.match(await totals.nth(1).textContent(), /^сегодня, \d\d:\d\d$/);
  assert.equal(await totals.nth(2).textContent(), "2 мин");
  assert.equal(await page.getByRole("tab").count(), 7);
  assert.equal(await description.getAttribute("aria-selected"), "true");
  await page.getByRole("button", { name: "Найти запись VNDB" }).waitFor();
  await section("Теги VNDB").click();
  assert.ok(await page.getByRole("tabpanel").getByRole("button", { name: "Найти запись VNDB" }).isVisible());
  await page.getByRole("tabpanel").getByRole("button", { name: "Найти запись VNDB" }).click();
  await page.getByRole("dialog", { name: "Поиск игры" }).waitFor();
  await nav("Закрыть окно VNDB");
  assert.equal(await description.getAttribute("aria-selected"), "true");
  assert.deepEqual(await page.evaluate(() => window.castQueries), []);
  await description.press("Control+ArrowLeft");
  assert.equal(await description.getAttribute("aria-selected"), "true");
  await description.press("ArrowLeft");
  assert.ok(await history.evaluate(el => document.activeElement === el));
  assert.equal(await history.getAttribute("aria-selected"), "true");
  assert.equal(await page.getByRole("tabpanel").count(), 1);
  const beforeStats = await page.evaluate(() => window.sessionQueries.length);
  await nav("Статистика");
  await page.locator(".overview").waitFor();
  assert.equal(await page.evaluate(() => window.sessionQueries.length), beforeStats);
  await page.evaluate(() => window.completeDetail());
  await page.waitForFunction(() => document.querySelector(".details.panel")?.innerText.replace(/\s/g,"").includes("50000"));
  assert.equal(await page.locator(".details.panel strong").nth(1).textContent(), "30 с");
  await page.evaluate(() => { window.failDetail = true; });
  await nav("Назад");
  await history.click();
  await nav("Повторить");
  await rows.first().waitFor();
  assert.equal(await rows.count(), 10);
  await nav("Библиотека");
  await page.locator(".game-row").nth(1).click();
  assert.equal(await description.getAttribute("aria-selected"), "true");
  assert.deepEqual(await page.evaluate(() => window.syncQueries), []);
  const sync = page.locator("details.game-sync");
  await sync.locator("summary").click({ timeout: 1800 });
  await sync.getByText("Sample read error", { exact: false }).waitFor();
  await sync.getByRole("button", { name: "Повторить" }).click();
  await sync.getByText("Ошибка отправки").waitFor();
  assert.ok((await sync.innerText()).includes("2025"));
  assert.ok((await sync.innerText()).includes("Требует решения"));
  const recheck = sync.getByRole("button", {name:"Сверить заново с VNDB"});
  const removeFromList = sync.getByRole("button", {name:"Удалить из личного списка VNDB…"});
  assert.equal(await removeFromList.count(), 0);
  await recheck.click({timeout:2000});
  const recheckDialog = page.getByRole("dialog", {name:"Сверить игру с VNDB заново?"});
  await recheckDialog.getByRole("button", {name:"Отмена"}).click();
  assert.deepEqual(await page.evaluate(() => window.rechecked), []);
  await recheck.click();
  await recheckDialog.getByRole("button", {name:"Сбросить сверку"}).click();
  await sync.getByText("Нужна сверка").first().waitFor();
  assert.equal(await recheck.count(), 0);
  assert.deepEqual(await page.evaluate(() => window.rechecked), [{game:2, vn:"v2", mode:"recheck"}]);
  assert.deepEqual(await page.evaluate(() => window.resumed), []);
  await sync.locator("summary").click();
  await sync.locator("summary").click();
  await sync.getByText("Запись удалена из списка VNDB.").waitFor();
  assert.equal(await sync.locator("dd").count(), 0);
  assert.equal(await recheck.count(), 0);
  assert.deepEqual(await page.evaluate(() => window.syncQueries), Array(4).fill({ game: 2, vn: "v2" }));
  const reactivate = sync.getByRole("button", { name: "Возобновить синхронизацию" });
  await reactivate.click({ timeout: 2500 });
  const confirm = page.getByRole("dialog", { name: "Возобновить синхронизацию этой игры?" });
  await confirm.getByRole("button", { name: "Отмена" }).click();
  assert.deepEqual(await page.evaluate(() => window.resumed), []);
  await reactivate.click();
  const accept = confirm.getByRole("button", { name: "Возобновить", exact: true });
  await accept.click();
  await confirm.getByText("Sample busy", { exact:false }).waitFor();
  await accept.click();
  await sync.getByText("Нужна сверка").first().waitFor();
  assert.equal(await sync.getByText("Нужна сверка").count(),3);
  assert.deepEqual(await page.evaluate(() => window.resumed), Array(2).fill({ game: 2, vn: "v2", mode:"resume" }));
  assert.equal(await page.evaluate(() => window.noteQueries ?? 0), 0);
  const notePanel = page.locator("details").filter({has:page.getByText("Заметка VNDB", {exact:true}).and(page.locator("summary"))});
  await notePanel.locator("summary").click({timeout:1800});
  const note = notePanel.getByRole("textbox");
  assert.equal(await note.inputValue(), "Old");
  const saveNote = notePanel.getByRole("button", {name:"Сохранить заметку VNDB"});
  await note.fill("My draft");
  await saveNote.click();
  await notePanel.getByText("Imported", {exact:true}).waitFor();
  assert.equal(await note.inputValue(), "My draft");
  await notePanel.getByRole("button", {name:"Использовать сохранённую версию"}).click();
  assert.equal(await note.inputValue(), "Imported");
  await note.fill("Final");
  await saveNote.click();
  await notePanel.getByText("Заметка пуста.", {exact:true}).waitFor();
  await notePanel.getByRole("button", {name:"Заменить моим текстом"}).click();
  await notePanel.getByText("Заметка сохранена в библиотеке.").waitFor();
  assert.equal(await note.inputValue(), "Final");
  assert.ok(await saveNote.isDisabled());
  assert.deepEqual(await page.evaluate(() => window.noteEdits), [
    {game:2, vn:"v2", expected:"Old", text:"My draft"},
    {game:2, vn:"v2", expected:"Imported", text:"Final"},
    {game:2, vn:"v2", expected:"", text:"Final"},
  ]);
  assert.equal(await page.evaluate(() => window.noteQueries), 1);
  await removeFromList.click({timeout:2400});
  await removeFromList.click();
  await sync.getByText("Rejected by test service", {exact:false}).waitFor();
  await removeFromList.click();
  await sync.getByText("Запись удалена из списка VNDB.").waitFor();
  assert.equal(await removeFromList.count(), 0);
  assert.equal(await note.inputValue(), "Final");
  assert.deepEqual(await page.evaluate(() => window.listRemovals),
    Array(3).fill({game:2, vn:"v2", user:"u41"}));
  assert.deepEqual(await page.evaluate(() => window.syncActivity), []);
  const historyButton = sync.getByRole("button", {name:"Последние операции"});
  await historyButton.click({timeout:2000});
  await sync.getByText("History busy", {exact:false}).waitFor();
  await sync.getByRole("button",{name:"Повторить"}).click();
  const activityRows = sync.locator(".sync-history li");
  await activityRows.last().waitFor();
  assert.equal(await activityRows.count(),3);
  assert.match(await activityRows.nth(1).innerText(),/Ошибка/);
  assert.match(await activityRows.last().innerText(),/Оценка/);
  assert.deepEqual(await page.evaluate(() => window.syncActivity), Array(2).fill({game:2,vn:"v2"}));
  await historyButton.click();
  await page.evaluate(() => {window.uncertain = true;});
  await sync.locator("summary").click();
  await sync.locator("summary").click();
  await sync.getByText(/Синхронизация игры приостановлена/).waitFor();
  assert.equal(await sync.getByText("Запись удалена из списка VNDB.").count(),0);
  await description.press("End");
  await rows.first().waitFor();
  assert.equal(await rows.count(), 10);
  assert.equal(await totals.nth(1).textContent(), "никогда");
  assert.equal(await totals.nth(2).textContent(), "—");
  assert.deepEqual(await page.evaluate(() => window.sessionQueries.slice(-4)), [
    { game: 1 }, { game: 1 }, { game: 1 }, { game: 2 },
  ]);
  const rating = page.locator(".score input");
  const buttons = page.locator(".quick-score button");
  assert.equal(await buttons.count(), 10);
  await buttons.nth(7).click();
  assert.equal(await rating.inputValue(), "8");
  assert.equal(await buttons.nth(7).getAttribute("aria-pressed"), "true");
  await rating.fill("8.5");
  assert.equal(await page.locator('.quick-score [aria-pressed="true"]').count(), 0);
  await history.press("Home");
  await description.press("ArrowRight");
  assert.equal(await information.getAttribute("aria-selected"), "true");
  const notes = page.getByRole("textbox", { name: "Заметки" });
  await notes.fill("Unsaved sample");
  await section("Жанры").click();
  const genres = page.getByRole("textbox", { name: "Свои жанры" });
  await genres.fill("Comedy");
  await section("Теги VNDB").click();
  const tags = page.locator(".tags");
  await tags.getByText("Sample", { exact: false }).first().waitFor();
  assert.ok(!(await tags.innerText()).includes("Secret"));
  const spoilers = page.getByRole("switch", { name: "Показывать спойлеры" });
  await spoilers.click();
  await tags.getByText("Secret", { exact: false }).first().waitFor();
  await section("Персонажи").click();
  await page.getByRole("searchbox", { name: "Найти персонажа" }).waitFor();
  assert.ok(await spoilers.isChecked());
  const findPerson = page.getByRole("searchbox", { name: "Найти персонажа" });
  await findPerson.fill("nobody");
  await page.getByText("Никого не нашли. Попробуйте другое имя.").waitFor();
  await findPerson.fill("demo");
  await page.locator(".cast button").first().waitFor();
  await section("Жанры").click();
  assert.equal(await genres.inputValue(), "Comedy");
  await genres.fill("");
  await section("Теги VNDB").click();
  await tags.getByText("Sample", { exact: false }).first().waitFor();
  assert.ok(!(await tags.innerText()).includes("Secret"));
  assert.deepEqual(await page.evaluate(() => window.castQueries), [false, true, false].map(spoilers => ({
    game: 2, vn: "v2", spoilers, token: null,
  })));
  await shots.click();
  await page.getByRole("button", { name: "Папка скриншотов" }).waitFor();
  assert.equal(await notes.isVisible(), false);
  await history.click();
  assert.equal(await rows.count(), 10);
  await information.click();
  assert.equal(await notes.inputValue(), "Unsaved sample");
  assert.equal(await rating.inputValue(), "8.5");
  await notes.fill("");
  const membership = page.locator("details.game-collections");
  assert.equal(await membership.evaluate(node => node.open), false);
  assert.ok((await membership.locator("summary").textContent()).includes("Набор 2"));
  await membership.locator("summary").click();
  const search = membership.getByRole("searchbox");
  await search.fill("НАБОР 50");
  const option = membership.getByRole("checkbox");
  assert.equal(await option.count(), 1);
  assert.equal(await option.isChecked(), false);
  await page.evaluate(() => { window.denyMembership = true; });
  await option.click();
  await page.getByText("Sample collection busy", { exact: false }).first().waitFor();
  assert.equal(await option.isChecked(), false);
  await option.click();
  await page.waitForFunction(() => document.querySelector(".game-collections summary")?.innerText.includes("Набор 50"));
  assert.equal(await option.isChecked(), true);
  assert.equal(await rating.inputValue(), "8.5");
  await nav("Убрать оценку");
  assert.equal(await rating.inputValue(), "");
  await nav("Библиотека");
  await page.locator(".game-row").first().click();
  await information.click();
  assert.equal(await membership.evaluate(node => node.open), false);
  await membership.locator("summary").click();
  assert.equal(await search.inputValue(), "");
  await information.press("Alt+ArrowLeft");
  await page.locator(".game-row").first().waitFor();
  await page.keyboard.press("Alt+ArrowRight");
  await description.waitFor();
  assert.equal(await description.getAttribute("aria-selected"), "true");
}

async function checkUnsaved(page) {
  const nav = name => page.getByRole("button", { name, exact: true }).click();
  const shortcut = page.getByTitle("Открыть следующую карточку с несохранёнными изменениями");
  await page.setViewportSize({ width: 860, height: 560 });
  await page.evaluate(() => { window.editSignals = []; });
  await page.getByRole("tab", { name: "Информация", exact: true }).click();
  const local = page.getByRole("textbox", { name: "Заметки" });
  await local.fill("local");
  await nav("Библиотека");
  await page.locator(".game-row").nth(1).click();
  await page.locator("summary").filter({ hasText: "Заметка VNDB" }).click();
  const note = page.getByRole("textbox", { name: "Текст заметки VNDB" });
  await note.fill("first");
  await note.fill("edited");
  await nav("Отвязать");
  await page.getByText("Сначала сохраните или отмените правки в заметке VNDB.", {exact:true}).waitFor();
  assert.equal(await page.locator("dialog[open]").count(), 0);
  await note.press("Control+s");
  await page.locator("blockquote").filter({ hasText: "Imported" }).waitFor();
  assert.match(await shortcut.innerText(), /2$/);
  await nav("Библиотека");
  await shortcut.click();
  assert.equal(await local.inputValue(), "local");
  assert.ok(await local.evaluate(el => el === document.activeElement));
  await nav("Отменить правки в карточке");
  assert.match(await shortcut.innerText(), /1$/);
  await shortcut.click();
  assert.equal(await note.inputValue(), "edited");
  await note.press("Control+s");
  assert.equal(await page.evaluate(() => window.noteEdits.length), 1);
  await nav("Использовать сохранённую версию");
  await shortcut.waitFor({ state: "detached" });
  assert.deepEqual(await page.evaluate(() => window.editSignals), [{pending:true}, {pending:false}]);
}

async function checkScanResults(page) {
  await page.setViewportSize({ width: 860, height: 560 });
  await page.keyboard.press("F5");
  const run = page.getByRole("button", { name: "Найти игры", exact: true });
  await run.click();
  const results = page.locator(".results .result");
  const actions = page.locator(".actions");
  const apply = actions.locator(".primary");
  await results.first().waitFor();
  assert.equal(await results.count(), 50);
  assert.equal(await apply.innerText(), "Применить (5000)");
  const pages = actions.locator("select");
  assert.equal(await pages.locator("option").count(), 100);
  await actions.getByRole("button", { name: "Снять выбор" }).click();
  await results.first().getByRole("checkbox").check();
  await results.last().scrollIntoViewIfNeeded();
  await actions.getByRole("button", { name: "Следующая страница" }).click();
  assert.equal(await results.first().locator("strong").innerText(), "Тест 51");
  await page.waitForFunction(() => {
    const row = document.querySelector(".results .result").getBoundingClientRect();
    const bar = document.querySelector(".actions").getBoundingClientRect();
    return row.top >= bar.bottom - 1 && row.bottom <= innerHeight && bar.right <= innerWidth;
  });
  await results.first().getByRole("checkbox").check();
  await pages.selectOption({ index: 99 });
  assert.equal(await results.last().locator("strong").innerText(), "Тест 5000");
  assert.equal(await actions.getByRole("button", { name: "Следующая страница" }).isDisabled(), true);
  await results.last().getByRole("combobox").selectOption("1");
  await pages.selectOption({ index: 0 });
  assert.ok(await results.first().getByRole("checkbox").isChecked());
  assert.equal(await apply.innerText(), "Применить (3)");
  await apply.click();
  await run.waitFor();
  assert.deepEqual(await page.evaluate(() => window.scanPicks), [
    { row: 0, exe: 0 }, { row: 50, exe: 0 }, { row: 4999, exe: 1 },
  ]);
  await page.evaluate(() => { window.scanCount = 51; });
  await run.click();
  await results.first().waitFor();
  await pages.selectOption({ index: 1 });
  assert.equal(await results.count(), 1);
  await page.evaluate(() => { window.scanCount = 1; });
  await page.getByRole("button", { name: "Повторить поиск", exact: true }).click();
  await pages.waitFor({ state: "detached" });
  assert.equal(await results.first().locator("strong").innerText(), "Тест 1");
}

async function checkAppearance(page) {
  await page.getByRole("button", { name: "Настройки", exact: true }).click();
  const themes = page.locator(".themes .palette");
  await themes.first().waitFor();
  const nav = page.locator(".settings-index nav");
  assert.equal(await nav.locator("button").count(), 15);
  const language = page.locator(".toggle.language select").first();
  for (const code of ["en", "ja", "uk", "ru"]) {
    await language.selectOption(code);
    await page.waitForFunction(value => document.documentElement.lang === value, code);
    for (const width of [900, 1180, 1280, 1600]) {
      await page.setViewportSize({ width, height: 800 });
      const layout = await page.evaluate(() => {
        const nav = document.querySelector(".settings-index");
        const body = document.querySelector(".settings-content");
        const main = document.querySelector("main");
        const tiles = Array.from(document.querySelectorAll(".palette"));
        return {
          side: nav.getBoundingClientRect().right <= body.getBoundingClientRect().left,
          columns: new Set(tiles.map(tile => tile.offsetLeft)).size,
          fits: main.scrollWidth <= main.clientWidth + 1 && nav.scrollWidth <= nav.clientWidth + 1 &&
            tiles.every(tile => tile.scrollWidth <= tile.clientWidth + 1),
        };
      });
      assert.deepEqual(layout, { side: width >= 1180, columns: 4, fits: true }, code + " at " + width);
    }
  }
  assert.equal(await themes.count(), 12);
  for (const tile of await themes.all()) {
    await tile.click();
    await page.waitForFunction(button => button.getAttribute("aria-pressed") === "true", await tile.elementHandle());
    assert.equal(await page.locator('.palette[aria-pressed="true"]').count(), 1);
  }
  await nav.getByRole("button", { name: "Библиотека" }).click();
  assert.equal(await nav.locator('[aria-current="page"]').innerText(), "Библиотека");
  await nav.getByRole("button", { name: "Внешний вид" }).click();
  await themes.first().waitFor();
  assert.equal(await page.locator("main").evaluate(node => node.scrollTop), 0);
}

async function trial(browser, folder, checks) {
  const viewport = checks === "fractional" ? null : { width: 1440, height: 900 };
  const page = await browser.newPage({ viewport, serviceWorkers: "block" });
  try {
    page.setDefaultTimeout(7500);
    const errors = [];
    page.on("pageerror", e => errors.push(e.message));
    await page.route("**/*", route => {
      const url = new URL(route.request().url());
      if (url.origin !== origin) return route.abort();
      if (url.pathname === "/") return route.fulfill({ path: resolve(folder, "index.html") });
      if (!/^\/assets\/[\w.-]+\.(js|css|woff2|ttf|png|svg|webp)$/.test(url.pathname)) return route.abort();
      return route.fulfill({ path: resolve(folder, url.pathname.slice(1)) });
    });
    await page.addInitScript(fixture);
    await page.goto(origin);
    await page.locator('.tile').first().waitFor();
    assert.ok(await page.locator(".card-wrap").count() < 161);
    const result = await page.evaluate(async () => {
      const box = document.querySelector(".search input");
      const samples = [];
      for (const [needle, expected] of [["sYnOnYm 5000", 1], ["", 5000], ["旅 049", 100], ["", 5000]]) {
        const start = performance.now();
        box.value = needle;
        box.dispatchEvent(new Event("input", { bubbles: true }));
        await new Promise(resolve => setTimeout(resolve, 0));
        const elapsed = performance.now() - start;
        if (+document.querySelector(".card-wrap")?.getAttribute("aria-setsize") !== expected) {
          throw Error("Unexpected result count for " + needle);
        }
        if (expected === 1 && !document.querySelector(".tile").title.includes("05000") &&
            !document.querySelector(".tile").textContent.includes("05000")) throw Error("Wrong game");
        if (needle) samples.push(elapsed);
      }
      return { render: window.rendered, search: (samples[0] + samples[1]) / 2 };
    });
    for (const button of [".tile", ".game-row"]) {
      if (button === ".game-row") await page.getByRole("button", { name: "Список", exact: true }).click();
      await page.locator(button).first().waitFor({ state: "attached" });
      await page.locator("main").evaluate(e => { e.scrollTop = e.scrollHeight; });
      const last = page.locator('.card-wrap[aria-posinset="5000"] ' + button);
      await last.waitFor();
      const bounds = await last.boundingBox();
      assert.ok(bounds && bounds.y < 900 && bounds.y + bounds.height > 0);
      const box = page.locator(".search input");
      await box.fill("sYnOnYm 5000");
      await page.locator('.card-wrap[aria-setsize="1"] ' + button).waitFor();
      await box.fill("");
      await page.locator('.card-wrap[aria-setsize="5000"] ' + button).first().waitFor();
      await page.locator("main").evaluate(e => { e.scrollTop = 0; });
      await page.locator('.card-wrap[aria-posinset="1"] ' + button).waitFor();
    }
    if (checks === "fractional") {
      assert.equal(await page.evaluate(() => devicePixelRatio), 1.5);
      await checkCatalogReturn(page);
    } else if (checks === "all") {
      await checkCatalogHeader(page);
      await checkHistory(page);
      await checkUnsaved(page);
      await checkCatalogReturn(page);
      await checkLibrarySearch(page);
      await checkLibraryKeys(page);
      await checkLibraryActions(page);
      await checkAppearance(page);
      await checkScanResults(page);
      await checkArtwork(page);
    }
    assert.deepEqual(errors, []);
    assert.ok(Number.isFinite(result.render));
    return result;
  } finally {
    await page.close();
  }
}

const browser = await chromium.launch({ channel: "msedge", headless: true });
try {
  const results = folders.map(() => []);
  const indices = folders.map((_, i) => i);
  for (let pair = -1; pair < 5; pair++) {
    for (const i of pair % 2 ? indices.toReversed() : indices) {
      const result = await trial(browser, folders[i], i === 0 && pair === -1 ? "all" : null);
      if (pair >= 0) results[i].push(result);
    }
  }
  for (const i of indices) {
    for (const key of ["render", "search"]) {
      const values = results[i].map(r => r[key]).sort((a, b) => a - b);
      console.log(i === 0 ? "current" : "reference", key, "ms", values.map(v => +v.toFixed(2)), "median", +values[2].toFixed(2));
    }
  }
} finally {
  await browser.close();
}

// Device emulation alone does not reproduce WebView2 layout rounding.
const scaled = await chromium.launch({
  channel: "msedge", headless: true,
  args: ["--force-device-scale-factor=1.5", "--window-size=1280,800"],
});
try {
  await trial(scaled, folders[0], "fractional");
} finally {
  await scaled.close();
}
