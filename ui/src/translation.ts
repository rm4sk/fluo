export const services = { google: "Google Translate", mymemory: "MyMemory", lingva: "Lingva Translate" };
export const languages = {
  ru: "Русский",
  uk: "Українська",
  be: "Беларуская",
  en: "English",
  de: "Deutsch",
  fr: "Français",
  es: "Español",
  it: "Italiano",
  pl: "Polski",
  pt: "Português",
  ja: "日本語",
  "zh-CN": "中文",
  ko: "한국어",
  kk: "Қазақ",
  lv: "Latviešu",
};
export type TranslationPrefs = {
  enabled: boolean;
  service: keyof typeof services;
  target: keyof typeof languages;
  auto: boolean;
  instance: string;
};
export type TranslationState = { prefs: TranslationPrefs; count: number };
export type Translation = Pick<TranslationPrefs, "service" | "target"> & {
  text: string;
  cached: boolean;
};
type Entry = { id: number; vndb_id: string; character?: string; spoilers?: boolean };
export function caption(value: Translation, tr = (key: string) => key) {
  return [services[value.service], languages[value.target], value.cached ? tr("Из кэша") : ""]
    .filter(Boolean)
    .join(" · ");
}
export function invalidServer(value: string) {
  try {
    const raw = value.trim();
    const url = new URL(raw);
    return (
      !raw.startsWith("https://") ||
      /[?#\\\r\n\t]/.test(raw) ||
      !url.host ||
      !raw.slice(8).split("/")[0] ||
      raw.slice(8).split("/")[0].includes("@") ||
      !!url.username ||
      !!url.password
    );
  } catch {
    return true;
  }
}
export function canAutoTranslate(prefs: TranslationPrefs) {
  return prefs.enabled && prefs.auto;
}
export function translationRequest(game: Entry | null, token: string, auto: boolean) {
  if (game?.character)
    return {
      game: game.id,
      vn: game.vndb_id,
      character: game.character,
      spoilers: !!game.spoilers,
      token,
      auto: false,
    };
  return { game: game?.id ?? null, vn: game?.vndb_id ?? null, token, auto };
}
type Call = <T>(method: string, args: Record<string, unknown>) => Promise<T>;
export function createTranslationTask(call: Call) {
  let active = "";
  function cancel() {
    const token = active;
    active = "";
    if (token) void call("cancel_translation", { token }).catch(() => {});
  }
  async function run(game: Entry | null, auto: boolean) {
    if (active) return;
    const token = crypto.randomUUID();
    active = token;
    try {
      const answer = await call<Translation>(
        "translate_description",
        translationRequest(game, token, auto),
      );
      if (token === active) return answer;
    } catch (e) {
      if (token === active) throw e;
    } finally {
      if (token === active) active = "";
    }
  }
  return { run, cancel };
}
