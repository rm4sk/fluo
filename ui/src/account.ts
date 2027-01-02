export type VnAccount = {
  id: string | null;
  username: string | null;
  stored: boolean;
  invalid: boolean;
  read: boolean;
  write: boolean;
  checked: string | null;
  initial: boolean;
  playtime: boolean;
  lastSync: string | null;
};
export type SyncField = "status" | "vote" | "notes";
export type Difference = {
  game: number;
  title: string;
  vn: string;
  field: SyncField;
  local: string;
  remote: string;
};
export type Comparison = {
  nonce: string;
  user: string;
  total: number;
  matched: number;
  equal: number;
  remote_only: number;
  items: Difference[];
  suggestions: { game: number; title: string; vn: string; name: string }[];
};
export function canReview(a: VnAccount) {
  return !!a.id && a.stored && !a.invalid && a.read && a.write;
}
export function accountLabel(a: VnAccount) {
  if (!a.id) return "Не подключён";
  if (!a.stored) return "Отключён";
  if (!canReview(a)) return "Нужна проверка";
  return "Подключён";
}
export function validToken(value: string) {
  return /^[!-~]{10,2048}$/.test(value.trim());
}
export const fields = { status: "Статус", vote: "Оценка", notes: "Заметка VNDB" };
export function showValue(field: SyncField, raw: string, tr = (key: string) => key, language = "ru") {
  if (field === "vote")
    return raw ? (Number(raw) / 10).toLocaleString(language, { minimumFractionDigits: 1 }) : tr("Без оценки");
  if (field === "status") {
    const labels = ["", "Прохожу", "Пройдено", "Приостановлено", "Брошено"];
    return raw
      ? raw
          .split(",")
          .map((n) => labels[Number(n)] ? tr(labels[Number(n)]) : n)
          .join(" + ")
      : tr("Без статуса");
  }
  return raw || tr("Пусто");
}
export function filterRows(rows: Difference[], query: string, field: SyncField | "all") {
  const term = query.trim().toLowerCase();
  return rows.filter(
    (r) =>
      (field === "all" || field === r.field) &&
      (!term || r.vn.includes(term) || r.title.toLowerCase().includes(term)),
  );
}
export type Choice = "later" | "local" | "server";
export type Queued = Difference & {
  pending: boolean;
  known: boolean;
  conflict: string | null;
  error: string | null;
  attempts: number;
};
export type Delivered = {
  sent: number;
  matched: number;
  conflicts: number;
  skipped: number;
  failed: number;
  cancelled: boolean;
  reason: string | null;
};
export type Applied = { imported: number; queued: number; held: number };
export function decisionId(row: Difference) {
  return row.game + ":" + row.field;
}
export function reviewChoices(rows: Difference[], choices: Record<string, Choice>) {
  return rows.map((row) => choices[decisionId(row)] ?? "later");
}
export function countChoices(items: Choice[]) {
  const result = { server: 0, local: 0, later: 0 };
  for (const item of items) result[item]++;
  return result;
}
export function pendingRows(rows: Queued[]) {
  return rows.filter((row) => row.pending && row.known && !row.conflict);
}
export function deliveryText(result: Delivered, tr = (key: string) => key) {
  const summary = [tr("Отправлено") + " — " + result.sent];
  if (result.matched) summary.push(tr("Уже совпало") + " — " + result.matched);
  if (result.skipped) summary.push(tr("Изменилось в процессе") + " — " + result.skipped);
  if (result.conflicts) summary.push(tr("Конфликтов") + " — " + result.conflicts);
  if (result.failed) summary.push(tr("Не отправлено") + " — " + result.failed);
  if (result.cancelled) summary.push(tr("Остановлено"));
  return summary.join(" · ");
}
