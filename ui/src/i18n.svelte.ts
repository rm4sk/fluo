import { message, normalizeLanguage, type Language } from "./locale";

// Reading the language inside tr() subscribes just the labels that use it.
export const locale = $state<{ language: Language }>({ language: "ru" });

export function setLanguage(code: string) {
  locale.language = normalizeLanguage(code);
  document.documentElement.lang = locale.language;
}

export function tr(text: string) {
  return message(locale.language, text);
}
