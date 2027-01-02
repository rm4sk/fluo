export type VndbPrefs = {
  identify: boolean;
  link: boolean;
  threshold: number;
  refresh: boolean;
  images: boolean;
  banner: boolean;
  days: number;
  language: "romaji" | "original" | "ru" | "en";
};
export type VndbStatus = { prefs: VndbPrefs; identify: number; refresh: number; deferred: number };
export type Mode = "maintenance" | "refresh" | "identify" | "retry";
export type ArtReport = { saved: number; failed: number; cancelled: boolean };
export type Progress = {
  artSaved: number;
  artFailed: number;
  total: number;
  done: number;
  updated: number;
  linked: number;
  pending: number;
  missed: number;
  skipped: number;
  failed: number;
  deferred: number;
  cancelled: boolean;
  reason: string;
};
export function hasSchedule(p: VndbPrefs) {
  return p.identify || p.refresh;
}
export function invalid(p: VndbPrefs) {
  if (!Number.isInteger(p.days) || p.days < 1 || p.days > 365)
    return "Период обновления должен быть от 1 до 365 дней.";
  if (!Number.isInteger(p.threshold) || p.threshold < 60 || p.threshold > 100)
    return "Порог совпадения должен быть от 60 до 100 %.";
  return "";
}
export function queueLabel(p: Progress | null, busy: boolean, tr = (key: string) => key) {
  if (!p?.total) return "";
  if (busy) return "VNDB · " + p.done + " " + tr("из") + " " + p.total;
  if (p.cancelled) return "VNDB · " + tr("Остановлено");
  if (p.deferred) return "VNDB · " + tr("Отложено") + " " + p.deferred;
  if (p.failed) return "VNDB · " + tr("Ошибок") + " " + p.failed;
  if (p.artFailed) return "VNDB · " + tr("Проверьте изображения");
  if (p.pending + p.missed) return "VNDB · " + tr("Проверить") + " " + (p.pending + p.missed);
  return "VNDB · " + tr("Обработано") + " " + p.done;
}
export function summary(p: Progress, tr = (key: string) => key) {
  const values: [string, number][] = [
    ["Обновлено", p.updated],
    ["Привязано", p.linked],
    ["Выбрать вручную", p.pending],
    ["Не найдено", p.missed],
    ["Изменилось в процессе", p.skipped],
    ["Ошибок", p.failed],
    ["Изображений загружено", p.artSaved],
    ["Ошибок загрузки изображений", p.artFailed],
    ["Отложено", p.deferred],
  ];
  return values
    .filter(([, n]) => n > 0)
    .map(([label, n]) => tr(label) + " — " + n)
    .join(" · ");
}
