import type { Game } from "./catalog";

export type ArtKind = "cover" | "banner";

export function gridSearch(request: ReturnType<typeof artRequest>, ticket: string, term: string | null) {
  if (term !== null && !term.trim()) return null;
  const { game, kind, expected } = request;
  return { game, kind, expected, ticket, term: term?.trim() ?? null };
}

export type EditionImage = {
  id: string;
  title: string;
  languages: string[];
  width: number;
  height: number;
};

// Only the index of the unfiltered result can select its native preview.
export function filterEditionArt(images: EditionImage[], query: string) {
  const term = query.trim().toLowerCase();
  return images.map((image, index) => ({ image, index })).filter(({ image }) => {
    const text = [image.id, image.title, ...image.languages, image.width + "×" + image.height];
    return text.join(" ").toLowerCase().includes(term);
  });
}

export function bannerRequest(source: Game) {
  const { game, expected } = artRequest(source, "banner");
  return { game, expected, vn: source.vndb_id };
}

export function artRequest(game: Game, kind: ArtKind) {
  return {
    game: game.id,
    kind,
    expected: { path: game[kind], custom: kind === "cover" ? game.custom_cover : game.custom_banner },
  };
}
