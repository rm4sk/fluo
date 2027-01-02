import type { Draft } from "./catalog";

export function editorTarget(saved: Draft, mine: Draft, note: boolean) {
  if (note) return { tab: "description", field: "vn-note" } as const;
  for (const field of ["title", "translator", "notes", "review"] as const) {
    if (saved[field] !== mine[field]) return { tab: "info", field } as const;
  }
  if (saved.genres !== mine.genres) return { tab: "genres", field: "genres" } as const;
  return { tab: "description", field: "save" } as const;
}

// Keep the order stable as a game moves between the active editor and parked drafts.
export function editedGames(parked: Iterable<number>, notes: Iterable<number>, active?: number) {
  const games = new Set(parked);
  for (const id of notes) games.add(id);
  if (active !== undefined) games.add(active);
  return [...games].sort((a, b) => a - b);
}

export function nextEditor(ids: number[], current?: number): number | undefined {
  const index = current === undefined ? -1 : ids.indexOf(current);
  return ids[index + 1] ?? ids[0];
}

export type NoteDraft = {
  vn: string;
  original: string | null;
  draft: string;
  conflict: string | null;
  busy: boolean;
  error: string;
  saved: boolean;
};

export function noteFor(cache: Map<number, NoteDraft>, game: number, vn: string): NoteDraft {
  const note = cache.get(game);
  if (note?.vn === vn) return note;
  return { vn, original: null, draft: "", conflict: null, busy: false, error: "", saved: false };
}

// A pending save can finish after the library or VNDB binding has changed.
export function releaseNote(cache: Map<number, NoteDraft>, game: number, note: NoteDraft) {
  if (cache.get(game) === note) cache.delete(game);
}
