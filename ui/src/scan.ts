export type ScanOptions = {
  roots: string[];
  excluded: string[];
  depth: number;
  startup: boolean;
  minutes: number;
};
export type Candidate = { relative: string; size: number; score: number; reasons: string[] };
export type Proposal = {
  title: string;
  folder: string;
  previous: string | null;
  action: "add" | "move" | "missing" | "returned";
  engine: string;
  steam_id: number | null;
  candidates: Candidate[];
  suggested: number | null;
};
export type ScanPlan = {
  steam: {
    unverified: number;
    skipped: number;
    failed: boolean;
    review: { game: number; title: string }[];
  };
  cache_failed?: boolean;
  rows: Proposal[];
  unreadable: string[];
  known: number;
  checked: number;
};
export function reviewCount(plan: ScanPlan) {
  return plan.rows.length + plan.steam.review.length;
}
export function scanRanges(count: number) {
  const size = 50;
  return Array.from({ length: Math.ceil(count / size) }, (_, index) => ({
    start: index * size,
    end: Math.min(count, (index + 1) * size),
  }));
}
export type Review = { id: string; plan: ScanPlan };
export type FolderPlan = Pick<Proposal, "folder" | "previous" | "title" | "candidates" | "suggested" | "engine"> & {
  game: number | null;
  previous_exe: string | null;
};
export function folderChoice(plan: FolderPlan, index: number | null, confirmedEmpty: boolean) {
  if (!plan.candidates.length) return index === null && confirmedEmpty;
  return index !== null && Number.isInteger(index) && index >= 0 && index < plan.candidates.length;
}
type Choice = { checked: boolean; exe: number | null };
export function initialChoices(rows: Proposal[]): Choice[] {
  return rows.map(({ action, suggested }) => ({
    checked: action === "add" && suggested !== null,
    exe: suggested,
  }));
}
export function ready(row: Proposal, choice: Choice) {
  if (row.action === "missing" || row.action === "returned") return choice.exe === null;
  return choice.exe !== null && !!row.candidates[choice.exe];
}
export function selected(rows: Proposal[], choices: Choice[]) {
  return choices.flatMap((choice, row) =>
    choice.checked && ready(rows[row], choice) ? [{ row, exe: choice.exe }] : [],
  );
}
export function bulk(rows: Proposal[], choices: Choice[], checked: boolean) {
  return choices.map((choice, index) => ({ ...choice, checked: checked && ready(rows[index], choice) }));
}
