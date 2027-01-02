import type { Game } from "./catalog";

export type DiskGame = Pick<Game, "id" | "folder">;
export type Measurement = { game_bytes: number; screenshot_bytes: number; roots: number; skipped: number };
const ttl = 30 * 60 * 1000;
const sizes = new Map<number, { folder: string; at: number; measurement: Measurement }>();

export function cachedSize(game: DiskGame, now = performance.now()): Measurement | null {
  const item = sizes.get(game.id);
  if (!item) return null;
  if (item.folder !== game.folder || now - item.at >= ttl) {
    sizes.delete(game.id);
    return null;
  }
  return item.measurement;
}

export function rememberSize(game: DiskGame, measurement: Measurement | null, now = performance.now()) {
  sizes.delete(game.id);
  if (!measurement || measurement.skipped || measurement.roots !== 1) return;
  if (sizes.size >= 512) {
    const oldest = sizes.keys().next();
    if (!oldest.done) sizes.delete(oldest.value);
  }
  sizes.set(game.id, { folder: game.folder, at: now, measurement });
}

export function clearSizes() {
  sizes.clear();
}
