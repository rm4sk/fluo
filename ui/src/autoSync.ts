export type AutoPrefs = {
  enabled: boolean;
  status: boolean;
  vote: boolean;
  notes: boolean;
  startup: boolean;
  exit: boolean;
  minutes: number;
};
export type AutoStatus = { prefs: AutoPrefs; lastCheck: string | null; message: string };
export function autoError(p: AutoPrefs) {
  if (p.enabled && !p.status && !p.vote && !p.notes) return "Выберите хотя бы одно поле для отправки.";
  if (!Number.isInteger(p.minutes) || p.minutes < 0 || p.minutes > 1440)
    return "Введите целое число от 0 до 1440.";
  return "";
}
export function autoFields(p: AutoPrefs, time: boolean, tr = (text: string) => text) {
  return [
    p.status && tr("статусы"),
    p.vote && tr("оценки"),
    p.notes && tr(time ? "заметки VNDB с игровым временем" : "заметки VNDB"),
  ]
    .filter(Boolean)
    .join(", ");
}
export function needsApproval(prev: AutoPrefs, next: AutoPrefs) {
  return (
    next.enabled &&
    (!prev.enabled ||
      (next.status && !prev.status) ||
      (next.vote && !prev.vote) ||
      (next.notes && !prev.notes))
  );
}
