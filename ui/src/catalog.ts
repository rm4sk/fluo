export type Game = {
  id: number;
  title: string;
  folder: string;
  exe: string | null;
  notes: string | null;
  review: string | null;
  favorite: boolean;
  hidden: boolean;
  status: number;
  total_seconds: number;
  chars_read: number;
  added: string;
  last_played: string | null;
  last_session_seconds: number;
  steam_id: number | null;
  vndb_id: string | null;
  identify_state: number;
  rating: number | null;
  missing: boolean;
  cover: string | null;
  custom_cover: boolean;
  custom_banner: boolean;
  banner: string | null;
  metadata: {
    sensitive: boolean;
    rating: number | null;
    released: string | null;
    search: string[];
    manual_translator: string | null;
    custom_genres: string[];
    genres: string[];
    tags: string[];
    developers: string[];
    translators: string[];
  };
};

export type CatalogRow = Omit<Game, "metadata"> & { metadata?: Game["metadata"] };

// Keep unlinked games cheap. All edits live in drafts, never in the defaults.
const emptyValues: string[] = [];
Object.freeze(emptyValues);
const emptyMetadata: Game["metadata"] = Object.freeze({
  sensitive: false,
  rating: null,
  released: null,
  manual_translator: null,
  search: emptyValues,
  custom_genres: emptyValues,
  genres: emptyValues,
  tags: emptyValues,
  developers: emptyValues,
  translators: emptyValues,
});

export function completeCatalog(catalog: { games: CatalogRow[] }): asserts catalog is { games: Game[] } {
  for (const game of catalog.games) game.metadata ??= emptyMetadata;
}

export const sorts = {
  Title: "По алфавиту",
  Playtime: "По времени игры",
  Added: "По дате добавления",
  LastPlayed: "По последнему запуску",
  VndbRating: "По рейтингу VNDB",
  UserRating: "По моей оценке",
  Year: "По году выпуска",
};
export type Sort = keyof typeof sorts;
export type Options = {
  grid: boolean;
  width: number;
  blur: boolean;
  sort: Sort;
  descending: boolean;
  compact: boolean;
  show_hidden: boolean;
  categories: Record<string, boolean>;
  show_ero_tags: boolean;
  hide_spoiler_tags: boolean;
  detect_steam: boolean;
  split_filters: boolean;
};

export function categoryVisible(
  key: string,
  count: number,
  selected: string,
  pinned: Options["categories"],
) {
  return key === "all" || (pinned[key] ?? (count > 0 || key === selected));
}

export function hasSteamApp({ steam_id }: Pick<Game, "steam_id">) {
  return steam_id !== null && Number.isInteger(steam_id) && steam_id > 0 && steam_id <= 0xffffffff;
}

export function byGroup(g: Game, group: string, now: number) {
  switch (group) {
    case "all":
      return true;
    case "fav":
      return g.favorite;
    case "recent":
      return !!g.last_played;
    case "added":
      return now - Date.parse(g.added) <= 30 * 86400000;
    case "steam":
      return hasSteamApp(g);
    case "review":
      return !g.vndb_id && (g.identify_state === 2 || g.identify_state === 3);
    case "missing":
      return g.missing;
    default:
      return group === "s" + g.status;
  }
}

const compareTitle = new Intl.Collator("ru", { sensitivity: "accent" }).compare;
function sortValue(g: Game, sort: Sort) {
  switch (sort) {
    case "Title":
      return g.title;
    case "Playtime":
      return g.total_seconds;
    case "Added":
      return Date.parse(g.added);
    case "LastPlayed":
      return g.last_played ? Date.parse(g.last_played) : null;
    case "UserRating":
      return g.rating;
    case "VndbRating":
      return g.metadata.rating;
    case "Year":
      return g.metadata.released;
  }
}

export function selectGames(
  games: Game[],
  group: string,
  query: string,
  options: Options,
  collection: number[],
  now: number,
) {
  const members = group.startsWith("c") ? new Set(collection) : null;
  const needle = query.trim().toLocaleLowerCase();
  const result = games.filter((g) => {
    if (!(members ? members.has(g.id) : byGroup(g, group, now))) return false;
    return (
      !needle ||
      [g.title, g.folder, ...g.metadata.search].some((s) => s.toLocaleLowerCase().includes(needle))
    );
  });
  const sort = group === "recent" ? "LastPlayed" : group === "added" ? "Added" : options.sort;
  const direction = group === "recent" || group === "added" || options.descending ? -1 : 1;
  return result.sort((a, b) => {
    const x = sortValue(a, sort);
    const y = sortValue(b, sort);
    if ((x == null) !== (y == null)) return x == null ? 1 : -1;
    const cmp =
      typeof x === "string" && typeof y === "string" ? compareTitle(x, y) : Number(x) - Number(y);
    return cmp * direction || compareTitle(a.title, b.title);
  });
}

export function lotteryPool(page: string, visible: Game[], filtered: Game[]) {
  return page === "library" && filtered.length ? filtered : visible;
}

export function gameEdit(g?: Game) {
  return {
    title: g?.title ?? "",
    translator: g?.metadata.manual_translator ?? "",
    genres: g?.metadata.custom_genres?.join("\n") ?? "",
    notes: g?.notes ?? "",
    review: g?.review ?? "",
    rating: g?.rating ?? undefined,
    status: g?.status ?? 0,
    hidden: g?.hidden ?? false,
    favorite: g?.favorite ?? false,
  };
}

export type Draft = ReturnType<typeof gameEdit>;
export type DraftKey = keyof Draft;
const fields = Object.keys(gameEdit()) as DraftKey[];

export function hasChanges(g: Game, edit: Draft) {
  const saved = gameEdit(g);
  return fields.some((key) => saved[key] !== edit[key]);
}

export function mergeDraft(mine: Draft, before: Draft, updated: Draft): Draft {
  const next = { ...mine };
  function adopt<K extends DraftKey>(key: K) {
    if (mine[key] === before[key] && mine[key] !== updated[key]) next[key] = updated[key];
  }
  fields.forEach(adopt);
  return next;
}

export function draftConflicts(mine: Draft, before: Draft, updated: Draft, pending: DraftKey[] = []) {
  return fields.filter((key) =>
    mine[key] !== updated[key] &&
    (pending.includes(key) || (mine[key] !== before[key] && before[key] !== updated[key])),
  );
}

export function editPayload(g: Game, edit: Draft) {
  const current = gameEdit(g);
  const changes: Partial<Record<DraftKey, { before: unknown; after: unknown }>> = {};
  for (const key of fields) {
    if (edit[key] === current[key]) continue;
    if (key === "genres") {
      const seen = new Set<string>();
      const after = edit.genres.split("\n").map((line) => line.trim()).filter((line) => {
        const name = line.toLowerCase();
        if (!name || seen.has(name)) return false;
        seen.add(name);
        return true;
      });
      changes.genres = { before: g.metadata.custom_genres ?? [], after };
    } else {
      const value = edit[key];
      const after = typeof value === "string" && key !== "notes" ? value.trim() : value;
      changes[key] = { before: current[key] ?? null, after: after ?? null };
    }
  }
  return changes;
}
