import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { parse } from "svelte/compiler";
import { languages, libraryLabels, message, withFolder, fileSize, gameCount, duration, gridTime, normalizeLanguage, lastPlayed } from "../src/locale.ts";
import messages from "../src/messages.json" with { type: "json" };
import { autoFields } from "../src/autoSync.ts";
import { disclosure } from "../src/discord.ts";
import { numeric } from "../src/playback.ts";
import { algorithms } from "../src/scaling.ts";
import { labels } from "../src/shortcuts.ts";
import { readingStatus, problem } from "../src/reading.ts";
import { facts, traits, groupCast, groupTags } from "../src/characters.ts";
import { editionSummary } from "../src/editions.ts";
import { invalid, queueLabel, summary } from "../src/maintenance.ts";
import { deliveryText, showValue } from "../src/account.ts";
import { conflict, warning } from "../src/shortcuts.ts";
import { status, describeProfile } from "../src/scaling.ts";
import { copyShot } from "../src/shot-actions.ts";
import { caption } from "../src/translation.ts";

test("Grid time uses short localized hours and at least one minute for played titles", () => {
  assert.equal(gridTime("ru", 0), "");
  assert.equal(gridTime("ru", 13), "1 мин");
  assert.equal(gridTime("en", 3599), "59 min");
  assert.equal(gridTime("ru", 5400), "1,5 ч");
  assert.equal(gridTime("en", 5400), "1.5 h");
  assert.equal(gridTime("uk", 7200), "2 год");
  assert.equal(gridTime("ja", 7200), "2時間");
});

test("Last launch follows calendar days in local time and the selected language", () => {
  const now = new Date(2026, 2, 9, 0, 5).getTime();
  const at = (day, hour = 23) => new Date(2026, 2, day, hour, 55).toISOString();
  assert.equal(lastPlayed("ru", null, now), "никогда");
  assert.equal(lastPlayed("en", "not a date", now), "—");
  assert.equal(lastPlayed("ru", new Date(now).toISOString(), now), "сегодня, 00:05");
  assert.equal(lastPlayed("ru", at(8), now), "вчера, 23:55");
  assert.equal(lastPlayed("ru", at(7), now), "2 дн. назад");
  assert.equal(lastPlayed("ru", at(3), now), "6 дн. назад");
  assert.equal(lastPlayed("ru", at(2), now), "2 марта 2026");
  assert.match(lastPlayed("en", at(8), now), /yesterday.*23:55/i);
  assert.match(lastPlayed("uk", at(8), now), /[ув]чора.*23:55/i);
  assert.match(lastPlayed("ja", at(8), now), /昨日.*23:55/);
  assert.equal(lastPlayed("en", at(7), now), "2 days ago");
  for (const language of Object.keys(languages)) {
    assert.ok(lastPlayed(language, null, now));
    assert.match(lastPlayed(language, at(2), now), /2026/);
  }
});

test("Shortcuts, scaling and screenshot errors translate with their actual data", async () => {
  const en = (key) => message("en", key);
  const key = { enabled: true, modifiers: 1, key: 115 };
  assert.equal(en(warning(key)), "Alt + F4 usually closes the window.");
  assert.equal(conflict({ MinimizeGame: key, Screenshot: key }, en),
    "Minimize game and Take screenshot both use Alt + F4. Choose different shortcuts.");
  assert.equal(describeProfile({ name: "Пион", game: null, id: 2 }, 2, en), "Пион (default)");
  const info = { algorithm: "fsr", dstWidth: 1920, dstHeight: 1080, captureMethod: "wgc" };
  assert.equal(status({ active: true, paused: true, info }, en), "Scaling paused. AMD FSR 1.0, 1920 × 1080, WGC");
  assert.equal(caption({ service: "google", target: "ja", cached: true }, en), "Google Translate · 日本語 · Cached");
  await assert.rejects(copyShot(1, 2, null, null, null, en), /Clipboard unavailable/);
});

test("VNDB character headings, dates and units follow the UI while names and traits stay intact", () => {
  const en = (key) => message("en", key);
  const p = { aliases: ["Настройки"], birthday: [2, 29], height: 165, sex: "f", role: "main" };
  assert.deepEqual(facts(p, en, "en"), [
    ["Other names", "Настройки"], ["Gender", "Female"], ["Birthday", "February 29"], ["Height", "165 cm"],
  ]);
  assert.equal(facts(p, (key) => message("ja", key), "ja")[2][1], "2月29日");
  assert.deepEqual(traits([{ group: "Hair", name: "Пион" }, { group: "Настройки", name: "Сохранить" }], en),
    [["Hair", "Пион"], ["Настройки", "Сохранить"]]);
  assert.equal(en(groupCast([p], "")[0].title), "Protagonist");
  assert.equal(en(groupTags([{ category: "cont" }])[0].title), "Content");
});

test("Edition attributes translate without touching the publisher or platform", () => {
  const item = { Languages: ["ja"], Rtype: "trial", Publishers: ["Пион"], Official: true, Platforms: ["Сохранить"], Patch: true };
  assert.equal(editionSummary(item, (key) => message("en", key)), "JA · demo · Пион · patch · Сохранить");
});

test("Metadata and list synchronization preserve counts, votes and unmodified personal notes", () => {
  const en = (key) => message("en", key);
  const queue = { total: 11, done: 8, updated: 4, missed: 1, deferred: 3 };
  assert.equal(en(invalid({ days: 0 })), "Use an update interval of 1 to 365 days.");
  assert.equal(queueLabel(queue, true, en), "VNDB · 8 of 11");
  assert.equal(queueLabel(queue, false, en), "VNDB · Deferred 3");
  assert.equal(summary(queue, en), "Updated — 4 · Not found — 1 · Deferred — 3");
  assert.equal(deliveryText({ sent: 4, conflicts: 1 }, en), "Sent — 4 · Conflicts — 1");
  assert.equal(showValue("status", "1,3", en, "en"), "Playing + Stalled");
  assert.equal(showValue("vote", "87", en, "en"), "8.7");
  assert.equal(showValue("notes", "Сохранить", en, "en"), "Сохранить");
  assert.equal(showValue("notes", "", en, "en"), "Empty");
});

test("Reading warnings and live connection states include localized labels and original numbers", () => {
  const en = (key) => message("en", key);
  const prefs = { server: true, client: true, clipboard: true, port: 3123, afk: 15 };
  assert.equal(en(problem({ ...prefs, port: 0 })), "Enter a port from 1024 to 65535.");
  assert.equal(readingStatus(prefs, { failed: false, clients: 3, connected: true }, en),
    "Server connections · 3 · Client connected · Clipboard enabled");
  assert.equal(readingStatus(prefs, { failed: true, connected: false }, en),
    "Could not open port 3123 · Client waiting to connect · Clipboard enabled");
  assert.equal(readingStatus(prefs, null, en), "");
});

test("Runtime labels and disclosure text follow the same language as the controls", () => {
  const en = (key) => message("en", key);
  assert.equal(autoFields({ status: true, vote: true, notes: true }, true, en), "statuses, ratings, VNDB notes with playtime");
  assert.equal(disclosure({ title: true, cover: true, button: true }, en), "Name, cover, VNDB link");
  const hints = Object.values(numeric).flatMap((f) => [f.title, f.hint]);
  for (const key of [...hints, ...Object.values(labels), ...algorithms.map((a) => a.hint)]) {
    assert.ok(Object.hasOwn(messages, key), key);
  }
});

test("Only explicit interface messages are localized in all supported languages", () => {
  assert.deepEqual(Object.keys(languages), ["ru", "en", "uk", "ja"]);
  assert.equal(normalizeLanguage(" UK "), "uk");
  assert.equal(normalizeLanguage("unknown"), "ru");
  assert.equal(message("en", "Библиотека"), "Library");
  assert.equal(message("ja", "Библиотека"), "ライブラリ");
  assert.equal(message("uk", "Настройки"), "Налаштування");
  assert.equal(message("ru", "Пион"), "Пион");
  assert.equal(message("en", "Лето 旅"), "Лето 旅");
  assert.equal(message("ja", "constructor"), "constructor");
  for (const [source, row] of Object.entries(messages)) {
    assert.equal(row.length, 3, source);
    assert.ok(row.every((text) => text.trim().length > 0), source);
  }
});


test("restoration notices preserve native profile names in all four languages", () => {
  for (const language of Object.keys(languages)) {
    for (const key of ["Fluo заменит текущую библиотеку и настройки. Прежние данные сохранятся в папке {folder}. Файлы игр останутся на месте.", "Библиотека восстановлена. Прежние данные сохранены в папке {folder}."]) {
      const phrase = message(language, key);
      if (language !== "ru") assert.notEqual(phrase, key);
      assert.equal(phrase.split("{folder}").length, 2);
      for (const path of ["PreviewData.previous", "D:\\Тест $& 旅\\Data.previous", "Local\\Fluo.previous"]) {
        const text = withFolder(phrase, path);
        assert.ok(text.includes(path));
        assert.ok(!text.includes("{folder}"));
      }
    }
  }
});

test("Library totals and playtime use the current interface language", () => {
  assert.equal(gameCount("ru", 21), "21 игра");
  assert.equal(gameCount("ru", 11), "11 игр");
  assert.equal(gameCount("uk", 22), "22 гри");
  assert.equal(gameCount("en", 0), "0 games");
  assert.equal(gameCount("en", 1), "1 game");
  assert.equal(gameCount("ja", 12), "12本");
  assert.equal(duration("ru", 7261), "2 ч 1 мин");
  assert.equal(duration("uk", 90), "1 хв");
  assert.equal(duration("en", 9), "9 s");
  assert.equal(duration("ja", 7320), "2時間2分");
});

test("Library and game controls have translations for text and accessibility labels", () => {
  const components = "App GameMenu GameFolder ArtPicker BannerPicker EditionArtPicker SteamGridKey SteamGridPicker SessionHistory DraftConflicts SidebarMenu Artwork FilterPanel Gallery ShotImage Activity ActivityChart DiskUsage StatsSettings TrackingSettings LaunchEditor ReadingSettings ScanPanel RelocateLibrary BackupPanel BackupSchedule DiscordSettings WindowSettings ScalingSettings VndbPane VnNotes VnArtwork EditionPicker Characters TranslatedDescription TranslationSettings MetadataSettings AccountSettings AutoSync SyncQueue ListReview".split(" ");
  function inspect(node, file) {
    if (!node || typeof node !== "object") return;
    if (node.type === "Text") assert.doesNotMatch(node.data, /[а-яё]/iu, file + " " + node.data);
    if (node.type === "CallExpression" && node.callee?.name === "tr") {
      const key = node.arguments[0]?.value;
      if (key) assert.ok(Object.hasOwn(messages, key), file + " " + key);
    }
    for (const [name, child] of Object.entries(node)) {
      if (!["metadata", "loc", "parent"].includes(name)) inspect(child, file);
    }
  }
  for (const component of components) {
    const source = readFileSync(new URL("../src/" + component + ".svelte", import.meta.url), "utf8");
    inspect(parse(source, { modern: true }).fragment, component);
  }
});

test("launcher candidates and storage statistics share localized binary units", () => {
  assert.equal(fileSize("ru", 512), "512 Б");
  assert.equal(fileSize("en", 1024), "1 KiB");
  assert.equal(fileSize("ru", 1572864), "1,5 МиБ");
  assert.equal(fileSize("en", 1024 ** 5), "1 PiB");
});

test("Only a preview profile promises to leave the main Fluo library untouched", () => {
  for (const language of Object.keys(languages)) {
    const preview = libraryLabels(language, "preview");
    const portable = libraryLabels(language, "portable");
    const installed = libraryLabels(language, "installed");
    const pending = libraryLabels(language, undefined);
    assert.ok(preview.isolated && preview.hint && preview.status);
    assert.equal(preview.status, message(language, "в играх · Тестовая библиотека"));
    assert.equal(new Set([preview.status, portable.status, installed.status]).size, 3);
    for (const labels of [portable, installed, pending]) {
      assert.equal(labels.isolated, false);
      assert.equal(labels.hint, "");
      assert.doesNotMatch(labels.status, /Preview|Тестов|Test library|テスト/iu);
    }
    assert.equal(pending.status, "");
    if (language !== "ru") {
      for (const kind of ["preview", "portable", "installed"]) {
        const labels = libraryLabels(language, kind);
        assert.notEqual(labels.status, libraryLabels("ru", kind).status);
        assert.notEqual(labels.releases, libraryLabels("ru", kind).releases);
      }
    }
  }
});
