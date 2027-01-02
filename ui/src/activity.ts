type SessionTotals = {
  count: number;
  chars: number;
  lines: number;
  average_seconds: number;
  speed: number;
  first_month: [number, number];
  months: number[];
  weekdays: number[];
};

// The report already uses local calendar months. Format their labels without
// moving the first of a month across a time-zone boundary.
export function monthSeries(
  { first_month: [year, month], months }: Pick<SessionTotals, "first_month" | "months">,
  language: string,
): Series {
  const format = new Intl.DateTimeFormat(language, { month: "short", year: "2-digit", timeZone: "UTC" });
  return months.map((seconds, i) => [
    format.format(Date.UTC(year, month - 1 + i, 1)).replace(" г.", ""),
    seconds,
  ]);
}

export type StatsOptions = {
  include_hidden: boolean;
  months: number;
  top_genres: number;
};
export type Series = [string, number][];
export type Summary = {
  activity: SessionTotals;
  games: number;
  seconds: number;
  played: number;
  linked: number;
  screenshots: number;
  average_rating: number | null;
  rated: number;
  by_status: number[];
  ratings: number[];
  years: Record<string, number>;
  top_games: [number, number][];
  genres: Series;
  genre_seconds: Series;
  developers: Series;
  tags: Series;
};
