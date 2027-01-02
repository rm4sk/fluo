export type Edition = {
  Id: string;
  Title: string;
  Rtype: string | null;
  Languages: string[];
  Mtl: boolean;
  Official: boolean;
  Patch: boolean;
  Freeware: boolean;
  Released: string | null;
  Platforms: string[];
  Publishers: string[];
  Developers: string[];
  MinAge: number | null;
};
export function languages(rows: Edition[]) {
  const rank = (lang: string) => (lang === "ru" ? 0 : lang === "en" ? 1 : lang === "ja" ? 3 : 2);
  return Array.from(new Set(rows.flatMap((r) => r.Languages))).sort(
    (a, b) => rank(a) - rank(b) || a.localeCompare(b),
  );
}
export function initialLanguage(rows: Edition[], current: string | null) {
  return (
    rows.find((r) => r.Id === current)?.Languages[0] ?? (languages(rows).includes("ru") ? "ru" : "")
  );
}
export function matchingEditions(
  rows: Edition[],
  language: string,
  mtl: boolean,
  hideTrial: boolean,
  current: string | null,
) {
  return rows.filter(
    (r) =>
      (!language || r.Languages.includes(language)) &&
      (!mtl || r.Mtl) &&
      (!hideTrial || r.Rtype !== "trial" || current === r.Id),
  );
}
export function editionSummary(item: Edition, tr = (key: string) => key) {
  const type: Record<string, string> = { complete: "полное", partial: "частичное", trial: "демоверсия" };
  return [
    item.Languages.join(", ").toUpperCase(),
    item.Rtype && Object.hasOwn(type, item.Rtype) ? tr(type[item.Rtype]) : null,
    item.Publishers.join(", "),
    item.Patch ? tr("патч") : null,
    !item.Official ? tr("неофициальное") : null,
    item.Mtl ? tr("машинный перевод") : null,
    item.Freeware ? tr("бесплатно") : null,
    item.Platforms?.join(", "),
    item.MinAge != null ? item.MinAge + "+" : null,
  ]
    .filter(Boolean)
    .join(" · ");
}
