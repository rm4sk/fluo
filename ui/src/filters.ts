import type { Game } from "./catalog";

export function emptyFilters() {
  return {
    genres: [] as string[],
    tags: [] as string[],
    developer: "",
    translator: "",
    yearFrom: "",
    yearTo: "",
    hoursFrom: "",
    hoursTo: "",
    vndb: 0,
    user: 0,
    favorite: false,
  };
}

export type Filters = ReturnType<typeof emptyFilters>;
const collator = new Intl.Collator("ru", { sensitivity: "accent" });
export function facets(games: Game[]) {
  const genres = new Map<string, number>();
  const tags = new Map<string, number>();
  const developers = new Set<string>();
  const translators = new Map<string, string>();
  for (const { metadata: m } of games) {
    for (const g of m.genres) genres.set(g, (genres.get(g) ?? 0) + 1);
    for (const t of m.tags) tags.set(t, (tags.get(t) ?? 0) + 1);
    for (const name of m.developers) developers.add(name);
    for (const name of m.translators) {
      const key = name.toLowerCase();
      if (!translators.has(key)) translators.set(key, name);
    }
  }
  const byCount = (map: Map<string, number>) =>
    [...map.entries()].sort(([a, x], [b, y]) => y - x || collator.compare(a, b));
  return {
    genres: byCount(genres),
    tags: byCount(tags),
    developers: [...developers].sort(collator.compare),
    translators: [...translators.values()].sort(collator.compare),
  };
}
export type Facets = ReturnType<typeof facets>;

// Reconcile after a profile refresh. Hidden metadata should not hold an invisible filter active.
export function retainAvailable(f: Filters, visible: Facets): Filters {
  return {
    ...f,
    genres: f.genres.filter((g) => visible.genres.some(([name]) => name === g)),
    tags: f.tags.filter((t) => visible.tags.some(([name]) => name === t)),
    developer: visible.developers.includes(f.developer) ? f.developer : "",
    translator: visible.translators.find((t) => t.toLowerCase() === f.translator.toLowerCase()) ?? "",
  };
}
function numberOrNull(text: string) {
  const n = Number(text.trim().replace(",", "."));
  return text.trim() && Number.isFinite(n) ? n : null;
}
export function compileFilters(input: Filters) {
  const {
    yearFrom,
    yearTo,
    hoursFrom,
    hoursTo,
    genres,
    tags,
    developer,
    translator,
    favorite,
    vndb,
    user,
  } = input;
  const bounds = {
    yearFrom: numberOrNull(yearFrom),
    yearTo: numberOrNull(yearTo),
    hoursFrom: numberOrNull(hoursFrom),
    hoursTo: numberOrNull(hoursTo),
  };
  const count =
    genres.length +
    tags.length +
    [developer, translator, favorite, vndb > 0, user > 0].filter(Boolean).length +
    Object.values(bounds).filter((n) => n !== null).length;
  return {
    genres,
    tags,
    developer,
    translator: translator.toLowerCase(),
    favorite,
    vndb,
    user,
    ...bounds,
    count,
  };
}
export function filterLibrary(games: Game[], q: ReturnType<typeof compileFilters>) {
  if (!q.count) return games;
  return games.filter((g) => {
    const m = g.metadata;
    if (q.favorite && !g.favorite) return false;
    if (q.user > 0 && (g.rating ?? 0) < q.user) return false;
    if (q.vndb > 0 && Math.round((m.rating ?? 0) * 10) < q.vndb * 100) return false;
    const hours = g.total_seconds / 3600;
    if ((q.hoursFrom !== null && hours < q.hoursFrom) || (q.hoursTo !== null && hours > q.hoursTo))
      return false;
    if (q.yearFrom !== null || q.yearTo !== null) {
      if (!m.released || !/^\d{4}/.test(m.released)) return false;
      const year = Number(m.released.slice(0, 4));
      if ((q.yearFrom !== null && year < q.yearFrom) || (q.yearTo !== null && year > q.yearTo))
        return false;
    }
    if (q.developer && !m.developers.includes(q.developer)) return false;
    if (q.translator && !m.translators.some((t) => t.toLowerCase() === q.translator)) return false;
    return (
      q.genres.every((genre) => m.genres.includes(genre)) && q.tags.every((tag) => m.tags.includes(tag))
    );
  });
}
