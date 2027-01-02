// Static UI copy only. Never pass library text, paths or metadata to message().
import messages from "./messages.json" with { type: "json" };

export const languages = { ru: "Русский", en: "English", uk: "Українська", ja: "日本語" };
export type Language = keyof typeof languages;
const position = { en: 0, uk: 1, ja: 2 } as const;

export function normalizeLanguage(code: string): Language {
  const name = code.trim().toLowerCase();
  return name === "en" || name === "uk" || name === "ja" ? name : "ru";
}

// Substitute after translation. A path may itself contain replacement tokens such as $&.
export function withFolder(label: string, folder: string) {
  return label.replace("{folder}", () => folder);
}

export function message(language: Language, text: string) {
  if (language === "ru" || !Object.hasOwn(messages, text)) return text;
  return messages[text as keyof typeof messages][position[language]] ?? text;
}

export type LibraryProfile = "preview" | "portable" | "installed";

export function libraryLabels(language: Language, profile?: LibraryProfile) {
  const isolated = profile === "preview";
  const status = profile === "portable" ? "в играх · portable"
    : profile === "installed" ? "в играх · Установленная версия"
    : isolated ? "в играх · Тестовая библиотека" : "";
  return {
    isolated,
    status: message(language, status),
    hint: isolated ? message(language, "Основная библиотека Fluo останется без изменений.") : "",
    releases: message(language, isolated
      ? "При запуске Fluo проверяет GitHub не чаще раза в 20 часов. Preview не устанавливает обновления."
      : "При запуске Fluo проверяет GitHub не чаще раза в 20 часов. Обновления устанавливаются вручную."),
  };
}

export function fileSize(language: Language, bytes: number) {
  const units = ["Б", "КиБ", "МиБ", "ГиБ", "ТиБ", "ПиБ"];
  let index = 0;
  while (bytes >= 1024 && index < units.length - 1) {
    bytes /= 1024;
    index++;
  }
  return bytes.toLocaleString(language, { maximumFractionDigits: 1 }) + " " + message(language, units[index]);
}

// Compare local calendar dates, including days when the clocks change.
function calendarDay(date: Date) {
  return Date.UTC(date.getFullYear(), date.getMonth(), date.getDate()) / 86_400_000;
}

export function lastPlayed(language: Language, value: string | null, now: number) {
  if (!value) return message(language, "никогда");
  const date = new Date(value);
  if (!Number.isFinite(date.getTime())) return "—";
  const days = Math.max(0, calendarDay(new Date(now)) - calendarDay(date));
  if (days < 7) {
    if (language === "ru" && days >= 2) return days + " дн. назад";
    const relative = new Intl.RelativeTimeFormat(language, {
      numeric: days < 2 ? "auto" : "always",
    }).format(-days, "day");
    if (days >= 2) return relative;
    const time = date.toLocaleTimeString(language, { hour: "2-digit", minute: "2-digit", hourCycle: "h23" });
    return relative + (language === "ja" ? " " : ", ") + time;
  }
  const full = date.toLocaleDateString(language, { day: "numeric", month: "long", year: "numeric" });
  return language === "ru" ? full.replace(/\sг\.$/, "") : full;
}

export function gameCount(language: Language, count: number) {
  if (language === "ja") return count + "本";
  if (language === "en") return count + (count === 1 ? " game" : " games");
  const forms = language === "uk" ? ["гра", "гри", "ігор"] : ["игра", "игры", "игр"];
  const form = new Intl.PluralRules(language).select(count);
  return count + " " + forms[form === "one" ? 0 : form === "few" ? 1 : 2];
}

const units = {
  ru: [" ч ", " мин", " с"],
  en: [" h ", " min", " s"],
  uk: [" год ", " хв", " с"],
  ja: ["時間", "分", "秒"],
};
// The library grid in 1.7.1 uses HoursShort. Detail pages keep full durations.
const hourFormats = new Map<Language, Intl.NumberFormat>();
export function gridTime(language: Language, seconds: number) {
  if (seconds <= 0) return "";
  const [hours, minutes] = units[language];
  if (seconds < 3600) return Math.max(1, Math.floor(seconds / 60)) + minutes;
  let formatter = hourFormats.get(language);
  if (!formatter) {
    formatter = new Intl.NumberFormat(language, { maximumFractionDigits: 1, useGrouping: false });
    hourFormats.set(language, formatter);
  }
  return formatter.format(seconds / 3600) + hours.trimEnd();
}

export function duration(language: Language, seconds: number) {
  const [hours, minutes, short] = units[language];
  if (seconds < 60) return seconds + short;
  const prefix = seconds >= 3600 ? Math.floor(seconds / 3600) + hours : "";
  return prefix + Math.floor((seconds % 3600) / 60) + minutes;
}
