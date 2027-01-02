import type { Game } from "./catalog";

export type Candidate = {
  id: string;
  title: string;
  alt: string | null;
  released: string | null;
  developers: string[];
  rating: number | null;
  cached: boolean;
};
export type Novel = Omit<Candidate, "id" | "cached"> & {
  description: string | null;
  length: number | null;
  age: number | null;
  languages: string[];
  publishers: string[];
  fetched: string | null;
  alternates: string[];
  originalLanguages: string[];
  platforms: string[];
  votes: number | null;
  lengthCategory: number | null;
};

type Translate = (key: string) => string;
const identity: Translate = (key) => key;

export function releaseDate(value: string | null, language: string, tr = identity) {
  if (!value) return "";
  if (value === "TBA") return tr("Не объявлено");
  const parts = /^(\d{4})-(\d{2})(?:-(\d{2}))?$/.exec(value);
  if (!parts) return value;
  const month = Number(parts[2]);
  const day = Number(parts[3] ?? 1);
  const date = new Date(Date.UTC(Number(parts[1]), month - 1, day));
  if (date.getUTCMonth() !== month - 1 || date.getUTCDate() !== day || date.getUTCFullYear() !== Number(parts[1])) return value;
  return date.toLocaleDateString(language, {
    year: "numeric", month: "long", day: parts[3] ? "numeric" : undefined, timeZone: "UTC",
  });
}

const lengths = ["", "Очень короткая (< 2 ч)", "Короткая (2–10 ч)", "Средняя (10–30 ч)", "Длинная (30–50 ч)", "Очень длинная (> 50 ч)"];

export function duration(minutes: number | null, category: number | null, language: string, tr = identity) {
  if (!minutes || minutes < 1) return category && lengths[category] ? tr(lengths[category]) : "";
  const unit = (value: number, name: string) =>
    value.toLocaleString(language, { style: "unit", unit: name, unitDisplay: "short" });
  const hours = Math.floor(minutes / 60);
  const values = [hours ? unit(hours, "hour") : "", minutes % 60 ? unit(minutes % 60, "minute") : ""];
  return "≈ " + new Intl.ListFormat(language, { type: "unit", style: "short" }).format(values.filter(Boolean));
}

export function languageList(codes: string[], language: string) {
  const names = new Intl.DisplayNames(language, { type: "language", languageDisplay: "standard", fallback: "none" });
  return codes.map((code) => {
    try {
      return names.of(code) ?? code;
    } catch {
      return code;
    }
  }).join(", ");
}

const platforms: Record<string, string> = {
  win: "Windows", lin: "Linux", mac: "macOS", and: "Android", ios: "iOS", web: "Браузер",
  swi: "Switch", ps4: "PS4", ps5: "PS5", psv: "PS Vita", psp: "PSP", ps3: "PS3", ps2: "PS2",
  xb1: "Xbox One", xbs: "Xbox Series", x36: "Xbox 360", dvd: "DVD", nds: "Nintendo DS", n3d: "3DS",
  dos: "DOS", p98: "PC-98", drc: "Dreamcast", sat: "Saturn",
};

export function platformList(codes: string[], tr = identity) {
  return codes.map((code) => Object.hasOwn(platforms, code) ? tr(platforms[code]) : code).join(", ");
}

export function novelRows(info: Novel, meta: Game["metadata"], language: string, tr = identity) {
  const updated = info.fetched ? Date.parse(info.fetched) : NaN;
  const rows = [
    ["Альтернативные названия", info.alternates.join("\n")],
    ["Разработчики", info.developers.join(", ")],
    ["Издатели", info.publishers.join(", ")],
    ["Переводчик", meta.translators.join(", ")],
    ["Языки", languageList(info.languages, language)],
    ["Язык оригинала", languageList(info.originalLanguages, language)],
    ["Платформы", platformList(info.platforms, tr)],
    ["Жанры", meta.genres.join(", ")],
    ["Голосов", info.votes?.toLocaleString(language) ?? ""],
    ["Данные VNDB обновлены", Number.isFinite(updated) ? new Date(updated).toLocaleString(language) : ""],
  ];
  return rows.filter(([, value]) => value).map(([name, value]) => [tr(name), value]);
}
export function candidateSubtitle(row: Candidate) {
  return [
    row.id,
    row.released?.slice(0, 4),
    row.developers.join(", "),
    row.rating == null
      ? null
      : (row.rating / 10).toLocaleString("ru-RU", { maximumFractionDigits: 2 }) + " / 10",
  ]
    .filter(Boolean)
    .join(" · ");
}
export function binding(
  game: Pick<Game, "id" | "vndb_id">,
  candidate: Pick<Candidate, "id" | "cached">,
  language: string,
) {
  return {
    game: game.id,
    expected: game.vndb_id,
    id: candidate.id,
    language,
    online: !candidate.cached,
  };
}
