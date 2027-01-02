export type DiscordPrefs = {
  enabled: boolean;
  mode: "InGame" | "All";
  application_id: string;
  title: boolean;
  cover: boolean;
  button: boolean;
  chars: boolean;
  hide_sensitive: boolean;
};
export function validId(id: string) {
  return id === "" || (/^[1-9]\d{14,19}$/.test(id) && BigInt(id) <= 18446744073709551615n);
}
export function disclosure(p: DiscordPrefs, tr = (text: string) => text) {
  if (!p.title) return tr("Без названия, обложки и ссылки");
  return [tr("Название"), p.cover && tr("обложка"), p.button && tr("ссылка VNDB")].filter(Boolean).join(", ");
}
